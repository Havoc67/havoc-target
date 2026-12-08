# Havoc

[![CI](https://github.com/Havoc67/havoc-crate/actions/workflows/ci.yml/badge.svg)](https://github.com/Havoc67/havoc-crate/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

**Documentation:** <https://joseph-6.gitbook.io/havoc-documentation/>

Stateful invariant testing for Soroban contracts. You describe the calls users can make and the properties that
must always hold; Havoc runs random call sequences in a fresh Soroban test `Env`, checks every property after every
step, and when one breaks it prints the shortest failing sequence it can find and the seed that regenerates it.

## Why it matters for Stellar

Unit tests check the paths you thought of. Accounting bugs in Soroban DeFi usually need a sequence: deposit, swap,
partial withdraw, then the books no longer balance. Havoc searches for those sequences inside `cargo test`, using
the same `soroban-sdk` test host your unit tests already use, so it needs no network, keys or extra tooling.

## What works today

| Feature | Where it is tested |
| --- | --- |
| Random sequences of typed actions (`action!`) with boundary-biased integers | `tests/detection.rs` |
| Invariants checked after setup and after every step (`invariant!`) | `tests/detection.rs`, `tests/features.rs` |
| Contract errors are rejections; panics and host traps are findings | `src/action.rs` unit tests, `tests/detection.rs` |
| Per-action list of acceptable contract error codes (`expect_errors`) | `tests/detection.rs` |
| Shrinking: steps are removed while the same failure still occurs | `tests/detection.rs` |
| Replay seed in every report, and `replay` for regression tests | `tests/detection.rs` |
| Optional CPU and memory limit per action | `tests/features.rs`, and the Wasm tests in [havoc-target](https://github.com/Havoc67/havoc-target) |
| SEP-41 invariant pack (non-negative balances and allowances, supply accounting) | `tests/features.rs` against the built-in Stellar Asset Contract |
| Ledger sequence and timestamp actions | `tests/features.rs` |

## Limitations

- **Authorization is usually mocked.** The examples call `env.mock_all_auths()`, so a missing `require_auth` is not
  detected. Havoc has no real-auth mode yet.
- **No TTL checks.** Since Protocol 23 the test host restores archived entries automatically, so a contract that
  forgets `extend_ttl` still passes. Havoc does not scan for expired entries.
- **Shrinking removes steps only.** Argument values are not reduced.
- **Budgets from natively registered contracts are low.** They skip the Wasm VM. Register compiled Wasm (see
  [Budgets](docs/concepts/budgets.md)) when the numbers matter.
- **Not on crates.io.** Depend on the git repository.

## Prior art

Read these before choosing a tool. [Soroban-Fuzzer](https://github.com/soroban-dev-labs/Soroban-Fuzzer) checks
missing auth, expired storage and mainnet-relative resource limits, and has a libFuzzer mode.
[Breakwater](https://breakwater.belvast.de/docs) adds OpenZeppelin smart-account policy attacks and exports failing
cases as tests. The [Stellar fuzzing guide](https://developers.stellar.org/docs/build/guides/testing/fuzzing) shows
`cargo-fuzz` and `cargo-afl` by hand. Havoc is smaller: two macros, one trait and no proptest dependency.

## Install

Rust 1.91 or newer and `soroban-sdk` 30.

```toml
[dev-dependencies]
havoc = { package = "soroban-havoc", git = "https://github.com/Havoc67/havoc-crate" }
soroban-sdk = { version = "30.0.0", features = ["testutils"] }
```

## Quick start

```rust,ignore
use havoc::prelude::*;
use soroban_sdk::testutils::Address as _;

struct VaultSystem {
    vault: VaultClient<'static>,
    users: Vec<Address>,
}

impl Harness for VaultSystem {
    fn setup(env: &Env) -> Self {
        env.mock_all_auths();
        let id = env.register(Vault, ());
        VaultSystem {
            vault: VaultClient::new(env, &id),
            users: (0..Self::ACTORS).map(|_| Address::generate(env)).collect(),
        }
    }

    fn actions() -> Vec<Action<Self>> {
        vec![
            action!("deposit", |s: Self, who: Actor, amt: Amount<1, 1_000>| {
                s.vault.try_deposit(&s.users[who.index()], &amt.0)
            }),
            action!("transfer", |s: Self, from: Actor, to: Actor, amt: Amount<1, 1_000>| {
                s.vault.try_transfer(&s.users[from.index()], &s.users[to.index()], &amt.0)
            })
            .expect_errors(&[1]), // 1 = insufficient balance
        ]
    }

    fn invariants() -> Vec<Invariant<Self>> {
        vec![invariant!("balances sum to total", |s: Self| {
            s.users.iter().map(|u| s.vault.balance(u)).sum::<i128>() == s.vault.total()
        })]
    }
}

#[test]
fn vault_books_balance() {
    havoc::run::<VaultSystem>(Config { runs: 200, seed: Some(11), ..Config::default() });
}
```

`tests/detection.rs` contains this vault with a self-transfer bug. Havoc reports it like this (real output):

```text
detection::VaultSystem<0> on run 1, step 2: invariant `balances sum to total` violated: `balances sum to total` evaluated to false
sequence (2 of 12 generated steps):
    1: Step::new("deposit", vec![Actor(2), Int(1)])
    2: Step::new("transfer", vec![Actor(2), Actor(2), Int(1)])
replay: HAVOC_SEED=0xb HAVOC_RUNS=1 HAVOC_DEPTH=30
```

Paste the printed steps into `havoc::replay` to keep the case as a regression test.

## API

| Item | Purpose |
| --- | --- |
| `Harness` | `setup` builds a fresh system per run; `actions` and `invariants` list what to call and check; `ACTORS` (default 3) |
| `action!(name, \|s: Self, p: T, ..\| body)` | A call with generated parameters. The body returns `()` or a client `try_*` result |
| `.expect_errors(&[codes])` | Only these contract error codes are acceptable; any other rejection is a finding |
| `.tolerate_traps()` | Count panics and traps from this action as rejections |
| `invariant!(name, \|s: Self\| bool)`, `Invariant::with_message` | A property checked after setup and every step |
| `Actor`, `Amount<MIN, MAX>`, `Bytes<N>`, `bool`, `u32`, `u64`, `i128` | Parameter types |
| `check::<H>(Config)` | Runs a campaign; returns `Stats` or a `Failure` |
| `run::<H>(Config)` | `check` that panics with the report, for `#[test]` |
| `replay::<H>(&Config, &[Step])` | Runs one fixed sequence |
| `advance_ledger`, `advance_time` | Built-in actions that move the ledger sequence and timestamp |
| `sep41::invariants(view)` | SEP-41 invariant pack |

The full reference, with failure kinds and report fields, is in [docs/reference/api.md](docs/reference/api.md).

## Configuration

| `Config` field | Default | Environment override |
| --- | --- | --- |
| `runs` | 256 | `HAVOC_RUNS` |
| `depth` (maximum steps per run) | 32 | `HAVOC_DEPTH` |
| `seed` | from the clock | `HAVOC_SEED` (decimal or `0x` hex) |
| `max_cpu_instructions` | none | none |
| `max_memory_bytes` | none | none |
| `shrink` | `true` | none |

No variable is a secret. See [.env.example](.env.example).

## Compatibility

| Component | Version |
| --- | --- |
| `soroban-sdk` | 30.0.0 (`testutils`) |
| Rust | 1.91 or newer |
| Protocol | whatever the `soroban-sdk` 30 test host implements |

## Documentation

The documentation site is at <https://joseph-6.gitbook.io/havoc-documentation/>. The [docs folder](docs/README.md) is its source: concepts, guides per reader, reference,
and the contribution backlog.

## Development

```sh
cargo fmt --all --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --all-targets --locked
```

Example contracts and their harnesses live in [havoc-target](https://github.com/Havoc67/havoc-target).

## Security

Havoc runs only in local tests and never signs or sends transactions. It is unaudited. See [SECURITY.md](SECURITY.md).

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md). Planned work is in [docs/wave-issues.md](docs/wave-issues.md).

## Maintainers

| GitHub |
| --- |
| [precious1joe](https://github.com/precious1joe) |

## Contributors

[![Contributors](https://contrib.rocks/image?repo=Havoc67/havoc-crate)](https://github.com/Havoc67/havoc-crate/graphs/contributors)

## License

[Apache-2.0](LICENSE)
