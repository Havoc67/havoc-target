//! Built-in actions that move the ledger forward, for time- and expiry-dependent logic.

use crate::{action, Action, Amount};
use soroban_sdk::testutils::Ledger as _;
use soroban_sdk::Env;

/// Seconds per ledger assumed by [`advance_ledger`].
const SECONDS_PER_LEDGER: u64 = 5;

/// An action named `advance_ledger` that closes 1 to 1,000 ledgers, moving the sequence
/// number and, at five seconds per ledger, the timestamp.
///
/// `env` returns the harness's environment: `havoc::advance_ledger(|s: &Self| &s.env)`.
pub fn advance_ledger<S: 'static>(env: fn(&S) -> &Env) -> Action<S> {
    action!("advance_ledger", |s: S, ledgers: Amount<1, 1_000>| {
        env(s).ledger().with_mut(|l| {
            l.sequence_number = l.sequence_number.saturating_add(ledgers.0 as u32);
            l.timestamp = l
                .timestamp
                .saturating_add(ledgers.0 as u64 * SECONDS_PER_LEDGER);
        })
    })
}

/// An action named `advance_time` that moves only the timestamp, by 1 second to 30 days.
///
/// `env` returns the harness's environment: `havoc::advance_time(|s: &Self| &s.env)`.
pub fn advance_time<S: 'static>(env: fn(&S) -> &Env) -> Action<S> {
    action!("advance_time", |s: S, seconds: Amount<1, 2_592_000>| {
        env(s)
            .ledger()
            .with_mut(|l| l.timestamp = l.timestamp.saturating_add(seconds.0 as u64))
    })
}
