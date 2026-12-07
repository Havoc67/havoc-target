//! The [`Harness`] trait: how a system under test is built and exercised.

use crate::{Action, Invariant};
use soroban_sdk::Env;

/// Describes a system of contracts to fuzz.
///
/// `setup` is called once per test sequence with a
/// fresh [`Env`], so it must be deterministic.
pub trait Harness: Sized + 'static {
    /// Number of distinct actors available to [`crate::Actor`] parameters. `setup`
    /// should create at least this many accounts.
    const ACTORS: usize = 3;

    /// Deploys contracts, funds actors and returns the system handle.
    ///
    /// Call `env.mock_all_auths()` here if the harness wants mocked authorization,
    /// otherwise keep real auth and use `env.mock_auths(..)` inside actions.
    fn setup(env: &Env) -> Self;

    /// The actions the fuzzer may perform. Names must be unique.
    fn actions() -> Vec<Action<Self>>;

    /// Invariants checked after setup and after every step.
    fn invariants() -> Vec<Invariant<Self>>;
}
