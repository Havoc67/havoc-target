# Changelog

## 0.1.0 - 2026-12-08

### Added
- Added working SEP-41 and AMM fixtures, local Havoc checks, and Wasm builds.
- `planted_bug` test: a pool that rounds withdrawals up must be found and shrunk by Havoc.
- Harnesses are generic over `Build` (`Native` or `Wasm`); `tests/wasm.rs` runs the campaigns on the compiled
  contracts with CPU and memory ceilings, and CI runs them after `stellar contract build`.
- `vendor-sync` workflow, Wave issue list and `scripts/create-issues.sh`.

### Fixed
- The token and pool now extend the TTL of their instance storage, and the pool extends share entries. Before, the
  Protocol 23 automatic restore in the test host hid the missing extensions.
