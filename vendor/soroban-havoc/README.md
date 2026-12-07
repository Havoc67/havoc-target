# Havoc

Run stateful invariant and resource checks on Soroban contracts in a local Rust test environment. Each run starts with a fresh ledger and uses the actions and checks supplied by its harness.

## Quick start

Use Rust 1.91 or newer, the compatible Soroban SDK, and a local checkout of `havoc-crate`.

```toml
[dev-dependencies]
havoc = { package = "soroban-havoc", path = "../havoc-crate" }
soroban-sdk = { version = "30.0.0", features = ["testutils"] }
```

Implement `Harness` to create contracts in the supplied `Env`. Define supported local actions with `action!` and invariants with `invariant!`. The [Stellar Asset Contract integration test](tests/features.rs) demonstrates this using the built-in SEP-41 invariant pack.

```rust,ignore
#[test]
fn token_state_stays_consistent() {
    havoc::run::<MyTokenHarness>(havoc::Config {
        runs: 100,
        depth: 20,
        seed: Some(42),
        ..havoc::Config::default()
    });
}
```

## API

| API | Purpose |
| --- | --- |
| `check` | Returns run statistics or the first diagnostic |
| `run` | Fails a Rust test on a diagnostic |
| `Harness` | Creates a fresh system and lists actions and invariants |
| `action!`, `invariant!` | Bind local inputs and checks to the system |
| `sep41::invariants` | Check non-negative balances and optional supply accounting |
| `advance_ledger`, `advance_time` | Test time-dependent behavior in the local ledger |

Diagnostics report the harness, run and step, and the violated condition. Expected contract errors can be listed per action. Optional CPU and memory limits apply to the most recent Soroban invocation in an action.

| Setting | Default | Override |
| --- | --- | --- |
| Runs | 256 | `HAVOC_RUNS` |
| Maximum steps per run | 32 | `HAVOC_DEPTH` |
| Seed | Derived from the local clock | `HAVOC_SEED` |
| CPU and memory limits | Disabled | `Config` |

## Verification

Run `cargo fmt --all --check`, `cargo clippy --all-targets --locked -- -D warnings`, and `cargo test --all-targets --locked`. Tests run against a real test-host Stellar Asset Contract with synthetic addresses and balances. [Havoc contract fixtures](https://github.com/Havoc67/havoc-target) show additional token and AMM tests.

Use local test environments with contracts you maintain. No network credentials are required. [Security](SECURITY.md) · [Contributing](CONTRIBUTING.md) · [Apache-2.0 license](LICENSE)
