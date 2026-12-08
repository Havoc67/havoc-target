//! Havoc harnesses for the example target systems. Read these as templates for your own.
//!
//! * [`TokenSystem`]: one SEP-41 token, checked with Havoc's built-in invariant pack.
//! * [`AmmSystem`]: two tokens and a pool, with cross-contract invariants.
//!
//! Both are generic over [`Build`], which decides how the contracts are registered:
//! [`Native`] (Rust code linked into the test, fast, CPU and memory metered low) or
//! [`Wasm`] (the compiled contracts run in the Soroban VM, so budget limits are realistic).

mod amm;
mod token;

pub use amm::AmmSystem;
pub use token::TokenSystem;

use havoc_target_amm::Amm;
use havoc_target_token::Token;
use soroban_sdk::{Address, Env};
use std::path::PathBuf;
use std::sync::OnceLock;

/// Registers the fixture contracts in a test `Env`.
pub trait Build: 'static {
    /// Registers a token whose admin is `admin` and returns its address.
    fn token(env: &Env, admin: &Address) -> Address;
    /// Registers a pool for `token_a` and `token_b` and returns its address.
    fn amm(env: &Env, token_a: &Address, token_b: &Address) -> Address;
}

/// Registers the contracts as native Rust code. CPU and memory figures skip the VM.
pub struct Native;

impl Build for Native {
    fn token(env: &Env, admin: &Address) -> Address {
        env.register(Token, (admin,))
    }

    fn amm(env: &Env, token_a: &Address, token_b: &Address) -> Address {
        env.register(Amm, (token_a, token_b))
    }
}

/// Registers the compiled contracts from `stellar contract build`.
///
/// The files are read from `HAVOC_TARGET_WASM_DIR`, or from
/// `target/wasm32v1-none/release` in this workspace when the variable is unset.
pub struct Wasm;

impl Build for Wasm {
    fn token(env: &Env, admin: &Address) -> Address {
        static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
        let wasm = BYTES.get_or_init(|| read_wasm("havoc_target_token.wasm"));
        env.register(wasm.as_slice(), (admin,))
    }

    fn amm(env: &Env, token_a: &Address, token_b: &Address) -> Address {
        static BYTES: OnceLock<Vec<u8>> = OnceLock::new();
        let wasm = BYTES.get_or_init(|| read_wasm("havoc_target_amm.wasm"));
        env.register(wasm.as_slice(), (token_a, token_b))
    }
}

/// Directory holding the compiled fixture contracts.
pub fn wasm_dir() -> PathBuf {
    match std::env::var_os("HAVOC_TARGET_WASM_DIR") {
        Some(dir) if !dir.is_empty() => PathBuf::from(dir),
        _ => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/wasm32v1-none/release"),
    }
}

fn read_wasm(name: &str) -> Vec<u8> {
    let path = wasm_dir().join(name);
    std::fs::read(&path).unwrap_or_else(|e| {
        panic!(
            "cannot read {}: {e}. Run `stellar contract build` first, or set HAVOC_TARGET_WASM_DIR",
            path.display()
        )
    })
}
