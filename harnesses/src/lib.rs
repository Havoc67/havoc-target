//! Havoc harnesses for the example target systems. Read these as templates for your own.
//!
//! * [`TokenSystem`]: one SEP-41 token, checked with Havoc's built-in invariant pack.
//! * [`AmmSystem`]: two tokens and a pool, with cross-contract invariants.

mod amm;
mod token;

pub use amm::AmmSystem;
pub use token::TokenSystem;
