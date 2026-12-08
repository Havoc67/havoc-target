# Havoc contract fixtures

[![CI](https://github.com/Havoc67/havoc-target/actions/workflows/ci.yml/badge.svg)](https://github.com/Havoc67/havoc-target/actions/workflows/ci.yml)
[![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-blue.svg)](LICENSE)

**Documentation:** <https://joseph-6.gitbook.io/havoc-documentation/>

A SEP-41 token and a constant-product AMM written for [Havoc](https://github.com/Havoc67/havoc-crate), with the
harnesses that test them. Use it to see what a Havoc harness looks like on a real multi-contract system, how a
planted bug is found and shrunk, and how the same harness measures CPU and memory on the compiled Wasm.

These contracts are examples. They are unaudited and have no deployment workflow. Do not use them with real value.

## What is here

| Path | Contents |
| --- | --- |
| `contracts/token` | SEP-41 token with `mint` (admin only) and `total_supply`. Balances in persistent storage, allowances in temporary storage, admin and supply in instance storage |
| `contracts/amm` | Two-asset constant-product pool with a 0.3% fee: `deposit`, `withdraw`, `swap`, `pool`, `shares` |
| `harnesses/src` | `TokenSystem` and `AmmSystem` harnesses, generic over how contracts are registered (`Native` or `Wasm`) |
| `harnesses/tests/token.rs`, `amm.rs` | 100-run campaigns that must pass |
| `harnesses/tests/planted_bug.rs` | A pool whose `withdraw` rounds up; Havoc must find it and shrink it to a few steps |
| `harnesses/tests/wasm.rs` | The same campaigns on the compiled Wasm with CPU and memory limits (ignored until the Wasm is built) |
| `harnesses/examples/check_contracts.rs` | Command-line run of both campaigns |
| `vendor/soroban-havoc` | Pinned source copy of havoc-crate, so this repo builds on its own |

## Invariants checked

| Harness | Invariant |
| --- | --- |
| Token | No negative balance; no negative allowance; balances of all holders sum to `total_supply` |
| AMM | Pool reserves equal the pool's token balances; user shares sum to `total_shares`; `reserve_a * reserve_b / total_shares²` never decreases; SEP-41 pack on token A including the pool as a holder |

## Quick start

Rust 1.91 or newer. The Wasm steps need the `wasm32v1-none` target and Stellar CLI 30.0.1 (CI pins this version).

```sh
cargo test --workspace --locked
cargo run --locked -p havoc-target-harnesses --example check_contracts

rustup target add wasm32v1-none
stellar contract build --locked
cargo test --locked -p havoc-target-harnesses --test wasm -- --ignored
```

If your Cargo target directory is not `./target`, set `HAVOC_TARGET_WASM_DIR` to the folder that holds
`havoc_target_token.wasm` and `havoc_target_amm.wasm`.

Longer campaigns: `HAVOC_RUNS=5000 cargo test --workspace --locked`. A failure prints `HAVOC_SEED`, `HAVOC_RUNS`
and `HAVOC_DEPTH` values that regenerate it.

## How the harnesses are set up

- Every run starts from a fresh `Env`, three generated user addresses and an admin. Nothing is shared between runs.
- Authorization is mocked with `env.mock_all_auths()`. The harnesses check accounting, not who may call what.
- Each AMM user starts with 10,000,000 units of each token. Deposits are 1 to 100,000 of each asset, swaps 1 to
  10,000, withdrawals 1% to 100% of the caller's shares.
- Expected contract errors are listed per action, so any other error fails the run.

## Configuration

| Variable | Default | Purpose |
| --- | --- | --- |
| `HAVOC_RUNS` | value in the test | Number of sequences |
| `HAVOC_DEPTH` | value in the test | Maximum steps per sequence |
| `HAVOC_SEED` | value in the test | Base seed |
| `HAVOC_TARGET_WASM_DIR` | `target/wasm32v1-none/release` | Where the Wasm tests read compiled contracts |
| `HAVOC_UPDATE_SNAPSHOT` | unset | Set to `1` with `--test wasm -- --ignored` to regenerate `harnesses/snapshots/resources.json` |

## Updating the vendored crate

`vendor/soroban-havoc` is a copy of the havoc-crate `src`, `tests`, `Cargo.toml`, `README.md` and `LICENSE`.
Copy them from a havoc-crate commit, record that commit below, and run the checks. The `vendor-sync` workflow
compares the copy with havoc-crate on demand.

Vendored from havoc-crate commit: `bb575ad6c41cd5b1aa90e08ec68937b09279cb24` (see CHANGELOG).

## Compatibility

| Component | Version |
| --- | --- |
| `soroban-sdk` | 30.0.0 |
| Rust | 1.91 or newer |
| Stellar CLI (Wasm build) | 30.0.1 in CI |

## Security

Example contracts for local tests only. See [SECURITY.md](SECURITY.md).

## Contributing

Read [CONTRIBUTING.md](CONTRIBUTING.md). Planned work is in [docs/wave-issues.md](docs/wave-issues.md). The
documentation site source lives in [havoc-crate/docs](https://github.com/Havoc67/havoc-crate/tree/main/docs).

## Maintainers

| GitHub |
| --- |
| [precious1joe](https://github.com/precious1joe) |

## Contributors

[![Contributors](https://contrib.rocks/image?repo=Havoc67/havoc-target)](https://github.com/Havoc67/havoc-target/graphs/contributors)

## License

[Apache-2.0](LICENSE)
