//! Local scenario generation, execution and diagnostic reporting.

use crate::gen::{Arg, Gen};
use crate::{Action, Harness, Invariant, Outcome};
use soroban_sdk::testutils::EnvTestConfig;
use soroban_sdk::Env;
use std::cell::Cell;
use std::fmt;
use std::panic::{self, AssertUnwindSafe};
use std::sync::Once;

/// Limits and input settings for a local test campaign.
#[derive(Clone, Debug)]
pub struct Config {
    /// Number of random sequences to try.
    pub runs: u32,
    /// Maximum sequence length (each sequence has 1..=depth steps).
    pub depth: usize,
    /// Base seed for local test inputs. The default uses the local clock.
    pub seed: Option<u64>,
    /// Flag any action whose last contract invocation used more CPU instructions than
    /// this. Natively registered contracts are metered lower than their Wasm builds.
    pub max_cpu_instructions: Option<u64>,
    /// Flag any action whose last contract invocation used more memory bytes than this.
    pub max_memory_bytes: Option<u64>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            runs: 256,
            depth: 32,
            seed: None,
            max_cpu_instructions: None,
            max_memory_bytes: None,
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

fn parse_u64(v: &str) -> Option<u64> {
    match v.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16).ok(),
        None => v.parse().ok(),
    }
}

/// Counters from a passing run.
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

/// A diagnostic from a local test run.
#[derive(Clone, Debug)]
pub struct Failure {
    /// What was violated.
    pub kind: FailureKind,
    /// Step index, or None when the initial state failed.
    pub step_index: Option<usize>,
    /// Index of the test run.
    pub run_index: u32,
    /// Harness type name.
    pub harness: &'static str,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} on run {}", self.harness, self.run_index + 1)?;
        if let Some(index) = self.step_index {
            write!(f, ", step {}", index + 1)?;
        } else {
            write!(f, ", during setup")?;
        }
        write!(f, ": {}", self.kind)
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

/// Executes `steps` on a fresh system. Returns the first finding and its step index.
fn execute<S: Harness>(
    actions: &[Action<S>],
    invs: &[Invariant<S>],
    generator: &mut Gen,
    len: usize,
    cfg: &Config,
    stats: &mut Stats,
) -> Option<(FailureKind, Option<usize>)> {
    let env = new_env();
    let mut sys = S::setup(&env);
    if let Some(k) = check_invariants(&sys, invs) {
        return Some((k, None));
    }
    for i in 0..len {
        let action = &actions[generator.below(actions.len() as u64) as usize];
        let args: Vec<Arg> = action
            .gens
            .iter()
            .map(|generate| generate(generator))
            .collect();
        let metered = cfg.max_cpu_instructions.is_some() || cfg.max_memory_bytes.is_some();
        if metered {
            // An action that calls no contract must not be charged for the previous
            // invariant check.
            env.cost_estimate().budget().reset_default();
        }
        let res = catch_quietly(|| (action.run)(&mut sys, &args));
        stats.steps += 1;
        let outcome = match res {
            Ok(o) => o,
            Err(p) => Outcome::Trap(panic_message(p)),
        };
        match outcome {
            Outcome::Ok => {}
            Outcome::Rejected(code) => {
                stats.rejected += 1;
                if let (Some(allowed), Some(c)) = (&action.expected, code) {
                    if !allowed.contains(&c) {
                        return Some((
                            FailureKind::UnexpectedError {
                                action: action.name.to_owned(),
                                code,
                            },
                            Some(i),
                        ));
                    }
                } else if action.expected.is_some() {
                    return Some((
                        FailureKind::UnexpectedError {
                            action: action.name.to_owned(),
                            code,
                        },
                        Some(i),
                    ));
                }
            }
            Outcome::Trap(message) => {
                if action.tolerate_traps {
                    stats.rejected += 1;
                } else {
                    return Some((
                        FailureKind::Trap {
                            action: action.name.to_owned(),
                            message,
                        },
                        Some(i),
                    ));
                }
            }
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

/// Check harness invariants and resource budgets in fresh local test environments.
pub fn check<S: Harness>(cfg: Config) -> Result<Stats, Box<Failure>> {
    let cfg = cfg.with_env_overrides();
    let actions = S::actions();
    let invs = S::invariants();
    validate(&actions);
    let base = cfg.seed.unwrap_or_else(time_seed);
    let mut stats = Stats::default();

    for run_index in 0..cfg.runs {
        let mut generator = Gen::new(base.wrapping_add(u64::from(run_index)), S::ACTORS);
        let len = 1 + generator.below(cfg.depth.max(1) as u64) as usize;
        stats.runs += 1;
        if let Some((kind, step_index)) =
            execute::<S>(&actions, &invs, &mut generator, len, &cfg, &mut stats)
        {
            return Err(Box::new(Failure {
                kind,
                step_index,
                run_index,
                harness: std::any::type_name::<S>(),
            }));
        }
    }
    Ok(stats)
}

/// Run the checks inside a test and fail it on the first diagnostic.
pub fn run<S: Harness>(cfg: Config) -> Stats {
    check::<S>(cfg).unwrap_or_else(|error| panic!("{error}"))
}
