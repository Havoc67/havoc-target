# Havoc contract fixtures

Local Soroban token and constant-product AMM examples that demonstrate balance, supply, reserve, and share accounting checks using [Havoc](https://github.com/Havoc67/havoc-crate).

## Quick start

Use Rust 1.91 or newer. This repo includes a pinned source copy of the companion Havoc crate so the fixtures can run independently.

```sh
cargo test --workspace --locked
cargo run --locked -p havoc-target-harnesses --example check_contracts
rustup target add wasm32v1-none
cargo build --locked --release --target wasm32v1-none -p havoc-target-token -p havoc-target-amm
```

The source in `vendor/soroban-havoc` comes from Havoc commit `15724dd43bf0afbf55de8013e4d61edb0d54c0b3` under Apache-2.0. When updating the snapshot, record the new source commit here and rerun the fixture checks.

| Fixture | Local behavior checked |
| --- | --- |
| `contracts/token` | Balances, supply and allowance accounting |
| `contracts/amm` | Pool balances match reserves, and accounted shares match total shares |
| `harnesses` | Fresh ledger setup, representative local user actions and contract checks |

The harnesses mock authorization and use synthetic accounts. They exercise native Soroban test contracts. The Wasm build makes separate compiled artifacts available for local inspection. Use the fixtures in test environments and keep them away from real funds.

[Security](SECURITY.md) · [Contributing](CONTRIBUTING.md) · [Apache-2.0 license](LICENSE)
