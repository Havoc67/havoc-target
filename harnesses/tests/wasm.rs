//! The fixture harnesses against the compiled contracts. Natively registered contracts skip
//! the Soroban VM, so only these runs give CPU and memory figures close to the network's.
//!
//! Ignored by default because they need `stellar contract build` first:
//!
//! ```sh
//! stellar contract build --locked
//! cargo test --locked -p havoc-target-harnesses --test wasm -- --ignored
//! ```

use havoc::{Config, Harness};
use havoc_target_harnesses::{AmmSystem, Native, TokenSystem, Wasm};
use soroban_sdk::testutils::EnvTestConfig;
use soroban_sdk::Env;

/// Regression ceilings for one top-level call, about twice the largest costs seen on the Wasm
/// build in CI on 2026-12-08 (a `deposit`: cpu 1,829,048, mem 2,581,076). They are not
/// network limits.
const MAX_CPU: u64 = 4_000_000;
const MAX_MEM: u64 = 5_200_000;

fn config() -> Config {
    Config {
        runs: 50,
        depth: 30,
        seed: Some(1),
        max_cpu_instructions: Some(MAX_CPU),
        max_memory_bytes: Some(MAX_MEM),
        ..Config::default()
    }
}

#[test]
#[ignore = "needs the compiled Wasm from `stellar contract build`"]
fn token_wasm_stays_under_the_budget() {
    let stats = havoc::run::<TokenSystem<Wasm>>(config());
    assert_eq!(stats.runs, 50);
}

#[test]
#[ignore = "needs the compiled Wasm from `stellar contract build`"]
fn amm_wasm_stays_under_the_budget() {
    let stats = havoc::run::<AmmSystem<Wasm>>(config());
    assert_eq!(stats.runs, 50);
}

/// CPU instructions of one swap of 1,000 token A into a 100,000 / 100,000 pool.
fn swap_cpu<S>(system: impl Fn(&Env) -> S, swap: impl Fn(&S)) -> (u64, u64) {
    let env = Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    });
    let s = system(&env);
    swap(&s);
    let budget = env.cost_estimate().budget();
    (budget.cpu_instruction_cost(), budget.memory_bytes_cost())
}

#[test]
#[ignore = "needs the compiled Wasm from `stellar contract build`"]
fn wasm_costs_more_than_native_for_the_same_swap() {
    fn run<B: havoc_target_harnesses::Build>() -> (u64, u64) {
        swap_cpu(
            |env| {
                let s = AmmSystem::<B>::setup(env);
                s.amm.deposit(&s.users[0], &100_000, &100_000);
                s
            },
            |s| {
                s.amm.swap(&s.users[1], &true, &1_000);
            },
        )
    }
    let (native_cpu, native_mem) = run::<Native>();
    let (wasm_cpu, wasm_mem) = run::<Wasm>();
    println!("swap native: cpu={native_cpu} mem={native_mem}; wasm: cpu={wasm_cpu} mem={wasm_mem}");
    assert!(wasm_cpu > native_cpu, "the VM must be metered");
    assert!(wasm_cpu <= MAX_CPU && wasm_mem <= MAX_MEM);
}

/// Per-action peak Soroban VM resource usage recorded in `harnesses/snapshots/resources.json`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ActionResources {
    cpu_instructions: u64,
    memory_bytes: u64,
    read_entries: u32,
    write_entries: u32,
}

impl ActionResources {
    fn from_env(env: &Env) -> Self {
        let budget = env.cost_estimate().budget();
        let res = env.cost_estimate().resources();
        Self {
            cpu_instructions: budget.cpu_instruction_cost(),
            memory_bytes: budget.memory_bytes_cost(),
            read_entries: res.disk_read_entries + res.memory_read_entries,
            write_entries: res.write_entries,
        }
    }

    fn max(self, other: Self) -> Self {
        Self {
            cpu_instructions: self.cpu_instructions.max(other.cpu_instructions),
            memory_bytes: self.memory_bytes.max(other.memory_bytes),
            read_entries: self.read_entries.max(other.read_entries),
            write_entries: self.write_entries.max(other.write_entries),
        }
    }
}

fn snapshot_path() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("snapshots/resources.json")
}

fn format_snapshot(entries: &std::collections::BTreeMap<String, ActionResources>) -> String {
    let mut out = String::from("{\n");
    for (i, (name, r)) in entries.iter().enumerate() {
        let comma = if i + 1 < entries.len() { "," } else { "" };
        out.push_str(&format!(
            "  \"{name}\": {{\n    \"cpu_instructions\": {},\n    \"memory_bytes\": {},\n    \"read_entries\": {},\n    \"write_entries\": {}\n  }}{comma}\n",
            r.cpu_instructions, r.memory_bytes, r.read_entries, r.write_entries
        ));
    }
    out.push_str("}\n");
    out
}

fn parse_snapshot(json: &str) -> std::collections::BTreeMap<String, ActionResources> {
    let mut map = std::collections::BTreeMap::new();
    let mut current_name: Option<String> = None;
    let mut cpu = 0u64;
    let mut mem = 0u64;
    let mut reads = 0u32;
    let mut writes = 0u32;
    for raw in json.lines() {
        let line = raw.trim().trim_end_matches(',');
        if line.ends_with(": {") {
            let name = line.trim_end_matches(": {").trim().trim_matches('"');
            current_name = Some(name.to_string());
            cpu = 0;
            mem = 0;
            reads = 0;
            writes = 0;
        } else if line == "}" {
            if let Some(name) = current_name.take() {
                map.insert(
                    name,
                    ActionResources {
                        cpu_instructions: cpu,
                        memory_bytes: mem,
                        read_entries: reads,
                        write_entries: writes,
                    },
                );
            }
        } else if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().trim_matches('"');
            let val = v.trim();
            match key {
                "cpu_instructions" => cpu = val.parse().expect("valid cpu_instructions"),
                "memory_bytes" => mem = val.parse().expect("valid memory_bytes"),
                "read_entries" => reads = val.parse().expect("valid read_entries"),
                "write_entries" => writes = val.parse().expect("valid write_entries"),
                _ => {}
            }
        }
    }
    map
}

/// Checks whether any metric in `current` exceeds `baseline` by more than 10%.
fn check_regression(
    baseline: &std::collections::BTreeMap<String, ActionResources>,
    current: &std::collections::BTreeMap<String, ActionResources>,
) -> Result<(), Vec<String>> {
    let mut failures = Vec::new();
    for (action, cur) in current {
        let Some(base) = baseline.get(action) else {
            failures.push(format!("{action}: missing from baseline snapshot"));
            continue;
        };
        let check_u64 = |metric: &str, b: u64, c: u64, out: &mut Vec<String>| {
            let limit = b.saturating_add(b / 10);
            if c > limit {
                out.push(format!(
                    "{action}.{metric}: {c} exceeds 110% of baseline {b} (limit {limit})"
                ));
            }
        };
        check_u64(
            "cpu_instructions",
            base.cpu_instructions,
            cur.cpu_instructions,
            &mut failures,
        );
        check_u64(
            "memory_bytes",
            base.memory_bytes,
            cur.memory_bytes,
            &mut failures,
        );
        check_u64(
            "read_entries",
            u64::from(base.read_entries),
            u64::from(cur.read_entries),
            &mut failures,
        );
        check_u64(
            "write_entries",
            u64::from(base.write_entries),
            u64::from(cur.write_entries),
            &mut failures,
        );
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures)
    }
}

fn measure_action<S>(system: impl Fn(&Env) -> S, call: impl Fn(&S)) -> ActionResources {
    let env = Env::new_with_config(EnvTestConfig {
        capture_snapshot_at_drop: false,
    });
    let s = system(&env);
    call(&s);
    ActionResources::from_env(&env)
}

fn collect_wasm_action_resources() -> std::collections::BTreeMap<String, ActionResources> {
    let mut out = std::collections::BTreeMap::new();
    let mut record = |name: &str, r: ActionResources| {
        out.entry(name.to_string())
            .and_modify(|prev: &mut ActionResources| *prev = prev.max(r))
            .or_insert(r);
    };

    record(
        "token.mint",
        measure_action(TokenSystem::<Wasm>::setup, |s| {
            s.token.mint(&s.users[0], &1_000);
        }),
    );
    record(
        "token.transfer",
        measure_action(
            |env| {
                let s = TokenSystem::<Wasm>::setup(env);
                s.token.mint(&s.users[0], &1_000);
                s
            },
            |s| {
                s.token.transfer(&s.users[0], &s.users[1], &250);
            },
        ),
    );
    record(
        "token.approve",
        measure_action(TokenSystem::<Wasm>::setup, |s| {
            let live_until = s.env.ledger().sequence() + 100;
            s.token.approve(&s.users[0], &s.users[1], &500, &live_until);
        }),
    );
    record(
        "token.transfer_from",
        measure_action(
            |env| {
                let s = TokenSystem::<Wasm>::setup(env);
                s.token.mint(&s.users[0], &1_000);
                let live_until = s.env.ledger().sequence() + 100;
                s.token.approve(&s.users[0], &s.users[1], &500, &live_until);
                s
            },
            |s| {
                s.token
                    .transfer_from(&s.users[1], &s.users[0], &s.users[2], &250);
            },
        ),
    );
    record(
        "token.burn",
        measure_action(
            |env| {
                let s = TokenSystem::<Wasm>::setup(env);
                s.token.mint(&s.users[0], &1_000);
                s
            },
            |s| {
                s.token.burn(&s.users[0], &250);
            },
        ),
    );
    record(
        "amm.deposit",
        measure_action(AmmSystem::<Wasm>::setup, |s| {
            s.amm.deposit(&s.users[0], &100_000, &100_000);
        }),
    );
    record(
        "amm.swap",
        measure_action(
            |env| {
                let s = AmmSystem::<Wasm>::setup(env);
                s.amm.deposit(&s.users[0], &100_000, &100_000);
                s
            },
            |s| {
                s.amm.swap(&s.users[1], &true, &1_000);
            },
        ),
    );
    record(
        "amm.withdraw",
        measure_action(
            |env| {
                let s = AmmSystem::<Wasm>::setup(env);
                s.amm.deposit(&s.users[0], &100_000, &100_000);
                s
            },
            |s| {
                let shares = s.amm.shares(&s.users[0]) / 2;
                s.amm.withdraw(&s.users[0], &shares);
            },
        ),
    );

    out
}

#[test]
#[ignore = "needs the compiled Wasm from `stellar contract build`"]
fn wasm_action_resources_match_snapshot() {
    let measured = collect_wasm_action_resources();
    let path = snapshot_path();
    if std::env::var_os("HAVOC_UPDATE_SNAPSHOT").is_some_and(|v| v == "1") {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).expect("create snapshots dir");
        }
        std::fs::write(&path, format_snapshot(&measured)).expect("write resource snapshot");
        return;
    }
    let raw = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "cannot read {}: {e}. Run with HAVOC_UPDATE_SNAPSHOT=1 to generate it",
            path.display()
        )
    });
    let baseline = parse_snapshot(&raw);
    if let Err(regressions) = check_regression(&baseline, &measured) {
        panic!(
            "Wasm resource regression (>10% above snapshot {}):\n  {}",
            path.display(),
            regressions.join("\n  ")
        );
    }
}

#[test]
fn resource_snapshot_regression_check_catches_extra_storage_write_on_swap() {
    let path = snapshot_path();
    let raw = std::fs::read_to_string(&path).expect("committed resources.json must exist");
    let baseline = parse_snapshot(&raw);
    assert!(
        baseline.contains_key("amm.swap"),
        "snapshot must include amm.swap"
    );
    assert!(check_regression(&baseline, &baseline).is_ok());

    let mut regressed = baseline.clone();
    regressed.get_mut("amm.swap").unwrap().write_entries += 1;
    let err = check_regression(&baseline, &regressed)
        .expect_err("adding a storage write to amm.swap must fail the 10% regression gate");
    assert!(
        err.iter().any(|m| m.contains("amm.swap.write_entries")),
        "expected amm.swap.write_entries regression, got: {err:?}"
    );
}
