//! Sequence generation, execution, shrinking and failure reports.

use crate::gen::{Arg, Gen};
use crate::{Action, Harness, Invariant, Outcome};
use soroban_sdk::testutils::EnvTestConfig;
use soroban_sdk::Env;
use std::cell::Cell;
use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Once;

/// Limits and input settings for a campaign.
#[derive(Clone, Debug)]
pub struct Config {
    /// Number of random sequences to try.
    pub runs: u32,
    /// Maximum sequence length (each sequence has 1..=depth steps).
    pub depth: usize,
    /// Base seed. Run `i` uses seed `base + i`. The default takes the base from the clock;
    /// a failure report always prints the seed that replays it.
    pub seed: Option<u64>,
    /// Flag any action whose last top-level contract invocation used more CPU instructions
    /// than this. Natively registered contracts are metered far lower than their Wasm builds.
    pub max_cpu_instructions: Option<u64>,
    /// Flag any action whose last top-level contract invocation used more memory bytes than this.
    pub max_memory_bytes: Option<u64>,
    /// Remove steps from a failing sequence while it still fails the same way.
    pub shrink: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            runs: 256,
            depth: 32,
            seed: None,
            max_cpu_instructions: None,
            max_memory_bytes: None,
            shrink: true,
        }
    }
}

impl Config {
    /// Applies `HAVOC_SEED`, `HAVOC_RUNS` and `HAVOC_DEPTH` environment overrides.
    /// Unset or empty variables are ignored.
    ///
    /// # Panics
    ///
    /// If a variable is set to something that is not a decimal or `0x` integer.
    pub fn with_env_overrides(mut self) -> Self {
        if let Some(s) = env_u64("HAVOC_SEED") {
            self.seed = Some(s);
        }
        if let Some(r) = env_u64("HAVOC_RUNS") {
            self.runs = u32::try_from(r).expect("HAVOC_RUNS does not fit in u32");
        }
        if let Some(d) = env_u64("HAVOC_DEPTH") {
            self.depth = usize::try_from(d).expect("HAVOC_DEPTH does not fit in usize");
        }
        self
    }
}

fn env_u64(name: &str) -> Option<u64> {
    let v = std::env::var(name).ok()?;
    let v = v.trim();
    if v.is_empty() {
        return None;
    }
    Some(parse_u64(v).unwrap_or_else(|| panic!("{name}={v} is not an unsigned integer")))
}

pub(crate) fn parse_u64(v: &str) -> Option<u64> {
    match v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => v.parse().ok(),
    }
}

/// Counters from a passing campaign.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Sequences executed.
    pub runs: u32,
    /// Steps executed.
    pub steps: u64,
    /// Steps rejected by contracts (expected failures).
    pub rejected: u64,
}

/// What went wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FailureKind {
    /// An invariant returned false (or panicked).
    Invariant {
        /// Invariant name.
        name: String,
        /// Failure detail.
        message: String,
    },
    /// An action trapped or panicked in the host.
    Trap {
        /// Action name.
        action: String,
        /// Panic or trap detail.
        message: String,
    },
    /// An action was rejected with an error code outside its `expect_errors` list.
    UnexpectedError {
        /// Action name.
        action: String,
        /// Contract error code, if any.
        code: Option<u32>,
    },
    /// An action exceeded the configured CPU or memory limit.
    Budget {
        /// Action name.
        action: String,
        /// CPU instructions used.
        cpu: u64,
        /// Memory bytes used.
        mem: u64,
    },
}

impl FailureKind {
    /// Two failures are "the same" for shrinking when they have the same kind and name the
    /// same invariant or action. Messages and measured values may differ.
    fn same_as(&self, other: &FailureKind) -> bool {
        use FailureKind::*;
        match (self, other) {
            (Invariant { name: a, .. }, Invariant { name: b, .. }) => a == b,
            (Trap { action: a, .. }, Trap { action: b, .. }) => a == b,
            (UnexpectedError { action: a, .. }, UnexpectedError { action: b, .. }) => a == b,
            (Budget { action: a, .. }, Budget { action: b, .. }) => a == b,
            _ => false,
        }
    }
}

impl fmt::Display for FailureKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FailureKind::Invariant { name, message } => {
                write!(f, "invariant `{name}` violated: {message}")
            }
            FailureKind::Trap { action, message } => {
                write!(f, "action `{action}` trapped: {message}")
            }
            FailureKind::UnexpectedError { action, code } => {
                write!(f, "action `{action}` failed with unexpected error {code:?}")
            }
            FailureKind::Budget { action, cpu, mem } => write!(
                f,
                "action `{action}` exceeded the budget limit (cpu={cpu}, mem={mem})"
            ),
        }
    }
}

/// One executed step: an action name and the arguments generated for it.
///
/// Failure reports print steps in this form, so a printed sequence can be pasted into
/// [`replay`] as a regression test.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// Name of the action, as given to [`action!`](crate::action!).
    pub action: String,
    /// Generated arguments, in parameter order.
    pub args: Vec<Arg>,
}

impl Step {
    /// Builds a step.
    pub fn new(action: impl Into<String>, args: Vec<Arg>) -> Self {
        Step {
            action: action.into(),
            args,
        }
    }
}

impl fmt::Display for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Step::new({:?}, vec!{:?})", self.action, self.args)
    }
}

/// A failure found by [`check`] or [`replay`].
#[derive(Clone, Debug)]
pub struct Failure {
    /// What was violated.
    pub kind: FailureKind,
    /// Index into `steps` of the failing step, or `None` when the state after `setup`
    /// already failed an invariant.
    pub step_index: Option<usize>,
    /// Index of the failing run within the campaign.
    pub run_index: u32,
    /// Seed of the failing run. `HAVOC_SEED=<seed> HAVOC_RUNS=1` with the same depth
    /// regenerates the original (unshrunk) sequence.
    pub seed: u64,
    /// Depth used when the sequence was generated.
    pub depth: usize,
    /// The failing sequence, ending with the failing step (shrunk if `Config::shrink`).
    pub steps: Vec<Step>,
    /// Length of the sequence before shrinking.
    pub original_len: usize,
    /// Harness type name.
    pub harness: &'static str,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} on run {}", self.harness, self.run_index + 1)?;
        match self.step_index {
            Some(index) => write!(f, ", step {}", index + 1)?,
            None => write!(f, ", during setup")?,
        }
        writeln!(f, ": {}", self.kind)?;
        if !self.steps.is_empty() {
            writeln!(
                f,
                "sequence ({} of {} generated steps):",
                self.steps.len(),
                self.original_len
            )?;
            for (i, step) in self.steps.iter().enumerate() {
                writeln!(f, "  {:>3}: {step}", i + 1)?;
            }
        }
        write!(
            f,
            "replay: HAVOC_SEED={:#x} HAVOC_RUNS=1 HAVOC_DEPTH={}",
            self.seed, self.depth
        )
    }
}

impl std::error::Error for Failure {}

thread_local! {
    static SILENT: Cell<u32> = const { Cell::new(0) };
}
static HOOK: Once = Once::new();

struct Silence;
impl Silence {
    fn new() -> Self {
        HOOK.call_once(|| {
            let prev = panic::take_hook();
            panic::set_hook(Box::new(move |info| {
                if SILENT.with(|s| s.get()) == 0 {
                    prev(info);
                }
            }));
        });
        SILENT.with(|s| s.set(s.get() + 1));
        Silence
    }
}
impl Drop for Silence {
    fn drop(&mut self) {
        SILENT.with(|s| s.set(s.get() - 1));
    }
}

/// Runs `f`, turning a panic into an error without printing it. Panics outside this
/// function (for example in `Harness::setup`) are reported normally.
fn catch_quietly<T>(f: impl FnOnce() -> T) -> std::thread::Result<T> {
    let _quiet = Silence::new();
    panic::catch_unwind(AssertUnwindSafe(f))
}

fn panic_message(p: Box<dyn std::any::Any + Send>) -> String {
    if let Some(s) = p.downcast_ref::<&str>() {
        s.to_string()
    } else if let Some(s) = p.downcast_ref::<String>() {
        s.clone()
    } else {
        "non-string panic payload".to_string()
    }
}

fn new_env() -> Env {
    // Do not write test snapshots to disk for every fuzz execution.
    Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    })
}

fn check_invariants<S: Harness>(sys: &S, invs: &[Invariant<S>]) -> Option<FailureKind> {
    for inv in invs {
        let res = catch_quietly(|| (inv.check)(sys));
        match res {
            Ok(Ok(())) => {}
            Ok(Err(message)) => {
                return Some(FailureKind::Invariant {
                    name: inv.name.clone(),
                    message,
                })
            }
            Err(p) => {
                return Some(FailureKind::Invariant {
                    name: inv.name.clone(),
                    message: format!("invariant panicked: {}", panic_message(p)),
                })
            }
        }
    }
    None
}

/// A planned step: index into the action list plus generated arguments.
type Planned = (usize, Vec<Arg>);

/// Generates the whole sequence for one run up front, so it can be replayed and shrunk.
fn plan<S>(actions: &[Action<S>], seed: u64, actors: usize, depth: usize) -> Vec<Planned> {
    let mut generator = Gen::new(seed, actors);
    let len = 1 + generator.below(depth.max(1) as u64) as usize;
    (0..len)
        .map(|_| {
            let a = generator.below(actions.len() as u64) as usize;
            let args = actions[a].gens.iter().map(|g| g(&mut generator)).collect();
            (a, args)
        })
        .collect()
}

/// Classifies one action outcome. Returns a finding, or `None` if the step is acceptable.
fn judge<S>(action: &Action<S>, outcome: Outcome, stats: &mut Stats) -> Option<FailureKind> {
    match outcome {
        Outcome::Ok => None,
        Outcome::Rejected(code) => {
            stats.rejected += 1;
            match (&action.expected, code) {
                (None, _) => None,
                (Some(allowed), Some(c)) if allowed.contains(&c) => None,
                (Some(_), _) => Some(FailureKind::UnexpectedError {
                    action: action.name.to_owned(),
                    code,
                }),
            }
        }
        Outcome::Trap(message) if action.tolerate_traps => {
            let _ = message;
            stats.rejected += 1;
            None
        }
        Outcome::Trap(message) => Some(FailureKind::Trap {
            action: action.name.to_owned(),
            message,
        }),
    }
}

/// Executes `steps` on a fresh system. Returns the first finding and its step index.
fn execute<S: Harness>(
    actions: &[Action<S>],
    invs: &[Invariant<S>],
    steps: &[Planned],
    cfg: &Config,
    stats: &mut Stats,
) -> Option<(FailureKind, Option<usize>)> {
    let env = new_env();
    let mut sys = S::setup(&env);
    if let Some(k) = check_invariants(&sys, invs) {
        return Some((k, None));
    }
    let metered = cfg.max_cpu_instructions.is_some() || cfg.max_memory_bytes.is_some();
    for (i, (a, args)) in steps.iter().enumerate() {
        let action = &actions[*a];
        if metered {
            // An action that calls no contract must not be charged for the previous
            // invariant check. The host also resets the budget before every top-level call.
            env.cost_estimate().budget().reset_default();
        }
        let res = catch_quietly(|| (action.run)(&mut sys, args));
        stats.steps += 1;
        let outcome = res.unwrap_or_else(|p| Outcome::Trap(panic_message(p)));
        if let Some(kind) = judge(action, outcome, stats) {
            return Some((kind, Some(i)));
        }
        if metered {
            let budget = env.cost_estimate().budget();
            let cpu = budget.cpu_instruction_cost();
            let mem = budget.memory_bytes_cost();
            if cfg.max_cpu_instructions.is_some_and(|m| cpu > m)
                || cfg.max_memory_bytes.is_some_and(|m| mem > m)
            {
                return Some((
                    FailureKind::Budget {
                        action: action.name.to_owned(),
                        cpu,
                        mem,
                    },
                    Some(i),
                ));
            }
        }
        if let Some(k) = check_invariants(&sys, invs) {
            return Some((k, Some(i)));
        }
    }
    None
}

/// Upper bound on re-executions spent shrinking one failure.
const SHRINK_BUDGET: usize = 2_000;

/// Removes chunks of steps (halves, then quarters, down to single steps) while the
/// sequence still fails the same way. Returns the shorter sequence and its failure.
fn shrink<S: Harness>(
    actions: &[Action<S>],
    invs: &[Invariant<S>],
    cfg: &Config,
    mut steps: Vec<Planned>,
    mut found: (FailureKind, Option<usize>),
) -> (Vec<Planned>, (FailureKind, Option<usize>)) {
    let mut tries = 0;
    let mut chunk = steps.len() / 2;
    while chunk >= 1 && tries < SHRINK_BUDGET {
        let mut start = 0;
        let mut removed_any = false;
        while start < steps.len() && tries < SHRINK_BUDGET {
            let end = (start + chunk).min(steps.len());
            let mut candidate = steps[..start].to_vec();
            candidate.extend_from_slice(&steps[end..]);
            tries += 1;
            let mut scratch = Stats::default();
            match execute::<S>(actions, invs, &candidate, cfg, &mut scratch) {
                Some((kind, Some(at))) if kind.same_as(&found.0) => {
                    candidate.truncate(at + 1);
                    steps = candidate;
                    found = (kind, Some(at));
                    removed_any = true;
                }
                _ => start += chunk,
            }
        }
        if !removed_any {
            chunk /= 2;
        } else {
            chunk = chunk.min(steps.len() / 2).max(1);
            if steps.len() == 1 {
                break;
            }
        }
    }
    (steps, found)
}

fn validate<S: Harness>(actions: &[Action<S>]) {
    assert!(!actions.is_empty(), "harness defines no actions");
    for (i, a) in actions.iter().enumerate() {
        assert!(
            actions[..i].iter().all(|b| b.name != a.name),
            "duplicate action name `{}`",
            a.name
        );
    }
}

fn time_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x5eed)
}

fn to_steps<S>(actions: &[Action<S>], planned: &[Planned]) -> Vec<Step> {
    planned
        .iter()
        .map(|(a, args)| Step::new(actions[*a].name, args.clone()))
        .collect()
}

/// Runs a campaign: `cfg.runs` random sequences, each on a fresh `Env`, checking every
/// invariant after setup and after every step. Returns counters, or the first failure
/// (shrunk when `cfg.shrink` is set).
///
/// `HAVOC_SEED`, `HAVOC_RUNS` and `HAVOC_DEPTH` override the matching `Config` fields.
pub fn check<S: Harness>(cfg: Config) -> Result<Stats, Box<Failure>> {
    let cfg = cfg.with_env_overrides();
    let actions = S::actions();
    let invs = S::invariants();
    validate(&actions);
    let base = cfg.seed.unwrap_or_else(time_seed);
    let mut stats = Stats::default();

    for run_index in 0..cfg.runs {
        let seed = base.wrapping_add(u64::from(run_index));
        let steps = plan(&actions, seed, S::ACTORS, cfg.depth);
        stats.runs += 1;
        if let Some(found) = execute::<S>(&actions, &invs, &steps, &cfg, &mut stats) {
            let mut steps = steps;
            let original_len = steps.len();
            let (steps, (kind, step_index)) = match found.1 {
                Some(at) => {
                    steps.truncate(at + 1);
                    if cfg.shrink {
                        shrink::<S>(&actions, &invs, &cfg, steps, found)
                    } else {
                        (steps, found)
                    }
                }
                None => (Vec::new(), found),
            };
            return Err(Box::new(Failure {
                kind,
                step_index,
                run_index,
                seed,
                depth: cfg.depth,
                steps: to_steps(&actions, &steps),
                original_len,
                harness: std::any::type_name::<S>(),
            }));
        }
    }
    Ok(stats)
}

/// Runs [`check`] inside a test and panics with the failure report on the first finding.
pub fn run<S: Harness>(cfg: Config) -> Stats {
    check::<S>(cfg).unwrap_or_else(|error| panic!("{error}"))
}

/// Executes one fixed sequence on a fresh system, for regression tests built from a
/// failure report. Only `max_cpu_instructions` and `max_memory_bytes` are read from `cfg`.
///
/// # Panics
///
/// If a step names an unknown action or has the wrong number or kind of arguments.
pub fn replay<S: Harness>(cfg: &Config, steps: &[Step]) -> Result<Stats, Box<Failure>> {
    let actions = S::actions();
    let invs = S::invariants();
    validate(&actions);
    let planned: Vec<Planned> = steps
        .iter()
        .map(|s| {
            let a = actions
                .iter()
                .position(|x| x.name == s.action)
                .unwrap_or_else(|| panic!("unknown action `{}`", s.action));
            assert_eq!(
                actions[a].gens.len(),
                s.args.len(),
                "action `{}` takes {} arguments",
                s.action,
                actions[a].gens.len()
            );
            (a, s.args.clone())
        })
        .collect();
    let mut stats = Stats {
        runs: 1,
        ..Stats::default()
    };
    match execute::<S>(&actions, &invs, &planned, cfg, &mut stats) {
        None => Ok(stats),
        Some((kind, step_index)) => Err(Box::new(Failure {
            kind,
            step_index,
            run_index: 0,
            seed: 0,
            depth: steps.len(),
            steps: steps[..step_index.map_or(0, |i| i + 1)].to_vec(),
            original_len: steps.len(),
            harness: std::any::type_name::<S>(),
        })),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_decimal_and_hex_seeds() {
        assert_eq!(parse_u64("42"), Some(42));
        assert_eq!(parse_u64("0x2a"), Some(42));
        assert_eq!(parse_u64("0X2A"), Some(42));
        assert_eq!(parse_u64("-1"), None);
        assert_eq!(parse_u64("seed"), None);
    }

    #[test]
    fn same_failure_ignores_messages_but_not_names() {
        let a = FailureKind::Invariant {
            name: "x".into(),
            message: "1".into(),
        };
        let b = FailureKind::Invariant {
            name: "x".into(),
            message: "2".into(),
        };
        let c = FailureKind::Invariant {
            name: "y".into(),
            message: "1".into(),
        };
        assert!(a.same_as(&b));
        assert!(!a.same_as(&c));
    }

    #[test]
    fn step_display_is_valid_rust() {
        let s = Step::new(
            "deposit",
            vec![Arg::Actor(1), Arg::Int(-5), Arg::Bool(true)],
        );
        assert_eq!(
            s.to_string(),
            r#"Step::new("deposit", vec![Actor(1), Int(-5), Bool(true)])"#
        );
    }
}
