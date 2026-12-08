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
