# Contributing to Havoc

Thank you for helping. Havoc takes part in the [Stellar Wave](https://www.drips.network/wave/stellar) on Drips.

## Before you start

1. Pick an open issue. Wave issues carry the `Stellar Wave` label and a complexity label.
2. Comment on the issue or apply through Drips, and wait to be assigned before you write code.
3. Keep one issue per pull request and write `Closes #<number>` in the description.

## Setup

Rust 1.91 or newer. The Wasm tests also need `rustup target add wasm32v1-none` and Stellar CLI 30.0.1. No network access or keys are needed.

```sh
git clone https://github.com/Havoc67/havoc-target
cd havoc-target
cargo test --workspace --locked
```

On Windows, the `x86_64-pc-windows-gnu` toolchain cannot link the contracts' `cdylib` (`export ordinal too large`).
Use the MSVC toolchain (`cargo +stable-x86_64-pc-windows-msvc test --workspace --locked`) or WSL.

## Checks (CI runs the same)

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
```

## Rules

- Every behaviour change comes with a test. A contract change needs a harness action or invariant that covers it, and a new bug class needs
  a planted-bug test in `harnesses/tests/planted_bug.rs`.
- Do not delete or weaken an existing test to make a change pass.
- Use synthetic addresses (`Address::generate`) and amounts. Never commit keys or `.env` files.
- No `unwrap()` in library code outside tests unless the invariant is documented next to it.
- Commit messages follow `type(scope): description`, for example `feat(runner): shrink integer arguments`.
- Update `CHANGELOG.md` and the docs page that describes the behaviour you changed.

## Vendored crate

Do not edit `vendor/soroban-havoc` here. Change havoc-crate first, then copy the files and record the commit
in README.md.

## Questions

Ask on the issue. Report security problems privately as described in [SECURITY.md](SECURITY.md).

## Wasm checks

```sh
stellar contract build --locked
cargo test --locked -p havoc-target-harnesses --test wasm -- --ignored
```
