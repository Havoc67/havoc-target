//! Built-in invariant pack for SEP-41 tokens.
//!
//! SEP-41 has no `total_supply`, so supply accounting is only checked when the
//! harness supplies the supply (for example from an extra method on its token).

use crate::Invariant;
use soroban_sdk::token::TokenClient;
use soroban_sdk::{Address, Env};

/// What the SEP-41 invariants need to look at, built fresh for every check.
pub struct TokenView {
    /// Environment the token lives in.
    pub env: Env,
    /// Token contract address.
    pub token: Address,
    /// Every account that may hold tokens.
    pub holders: Vec<Address>,
    /// Total supply, if the token exposes it.
    pub total_supply: Option<i128>,
    /// `true` if `holders` covers every possible holder, so balances must sum to the supply
    /// exactly. Otherwise they may only sum to at most the supply.
    pub closed_world: bool,
}

/// Returns the SEP-41 invariants:
///
/// * `sep41.no_negative_balance`: no holder balance is below zero.
/// * `sep41.no_negative_allowance`: no allowance between holders is below zero.
/// * `sep41.supply_accounting`: balances sum to the supply (or to at most the supply
///   if the world is not closed); only checked when `total_supply` is `Some`.
pub fn invariants<S: 'static>(view: fn(&S) -> TokenView) -> Vec<Invariant<S>> {
    vec![
        Invariant::with_message("sep41.no_negative_balance", move |s| {
            let v = view(s);
            let c = TokenClient::new(&v.env, &v.token);
            for (i, h) in v.holders.iter().enumerate() {
                let b = c.balance(h);
                if b < 0 {
                    return Err(format!("holder {i} has negative balance {b}"));
                }
            }
            Ok(())
        }),
        Invariant::with_message("sep41.no_negative_allowance", move |s| {
            let v = view(s);
            let c = TokenClient::new(&v.env, &v.token);
            for (i, from) in v.holders.iter().enumerate() {
                for (j, spender) in v.holders.iter().enumerate() {
                    let a = c.allowance(from, spender);
                    if a < 0 {
                        return Err(format!("allowance {i}->{j} is negative ({a})"));
                    }
                }
            }
            Ok(())
        }),
        Invariant::with_message("sep41.supply_accounting", move |s| {
            let v = view(s);
            let Some(supply) = v.total_supply else {
                return Ok(());
            };
            let c = TokenClient::new(&v.env, &v.token);
            let sum: i128 = v.holders.iter().map(|h| c.balance(h)).sum();
            if supply < 0 {
                return Err(format!("negative total supply {supply}"));
            }
            if v.closed_world && sum != supply {
                return Err(format!(
                    "balances sum to {sum} but total supply is {supply}"
                ));
            }
            if sum > supply {
                return Err(format!(
                    "balances sum to {sum}, above total supply {supply}"
                ));
            }
            Ok(())
        }),
    ]
}
