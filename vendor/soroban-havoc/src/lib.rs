//! # havoc
//!
//! A stateful invariant fuzzer for multi-contract Soroban systems. Write a
//! [`Harness`] (contracts, actors, [`action!`]s, [`invariant!`]s); Havoc runs random
//! local sequences in a Soroban test `Env` and checks invariants after every step.
//! A failure report prints the failing sequence (shrunk by removing steps) and the seed
//! that regenerates it; [`replay`] runs a printed sequence as a regression test.
//!
//! See the repository README for a full walkthrough.

mod action;
mod gen;
mod harness;
mod invariant;
mod ledger;
mod runner;
pub mod sep41;

pub use action::{Action, IntoOutcome, Outcome};
pub use gen::{Actor, Amount, Arg, Bytes, Gen, Param};
pub use harness::Harness;
pub use invariant::Invariant;
pub use ledger::{advance_ledger, advance_time};
pub use runner::{check, replay, run, Config, Failure, FailureKind, Stats, Step};

/// Everything a harness file usually needs.
pub mod prelude {
    pub use crate::{
        action, invariant, Action, Actor, Amount, Arg, Bytes, Config, Harness, Invariant, Step,
    };
    pub use soroban_sdk::{Address, Env};
}
