//! Harness for the constant-product pool: three contracts, cross-contract invariants.

use crate::{Build, Native};
use havoc::prelude::*;
use havoc::sep41::{self, TokenView};
use havoc_target_amm::{AmmClient, AmmError, Pool};
use havoc_target_token::TokenClient;
use soroban_sdk::testutils::Address as _;
use std::cell::Cell;
use std::marker::PhantomData;

/// Starting balance of each user in each token. Small enough that the invariant
/// arithmetic below cannot overflow `i128`.
const FUNDS: i128 = 10_000_000;

/// Two tokens, one pool and three liquidity providers / traders. `B` chooses how the
/// contracts are registered (native, compiled Wasm, or a test's own pool).
pub struct AmmSystem<B: Build = Native> {
    pub env: Env,
    pub token_a: TokenClient<'static>,
    pub token_b: TokenClient<'static>,
    pub amm: AmmClient<'static>,
    pub users: Vec<Address>,
    /// Pool state seen at the previous invariant check ("ghost state").
    previous: Cell<Pool>,
    build: PhantomData<B>,
}

impl<B: Build> AmmSystem<B> {
    fn holders(&self) -> Vec<Address> {
        let mut all = self.users.clone();
        all.push(self.amm.address.clone());
        all
    }
}

fn view_a<B: Build>(s: &AmmSystem<B>) -> TokenView {
    TokenView {
        env: s.env.clone(),
        token: s.token_a.address.clone(),
        holders: s.holders(),
        total_supply: Some(s.token_a.total_supply()),
        closed_world: true,
    }
}

fn view_b<B: Build>(s: &AmmSystem<B>) -> TokenView {
    TokenView {
        env: s.env.clone(),
        token: s.token_b.address.clone(),
        holders: s.holders(),
        total_supply: Some(s.token_b.total_supply()),
        closed_world: true,
    }
}

fn token_b_invariants<B: Build>() -> Vec<Invariant<AmmSystem<B>>> {
    use soroban_sdk::token::TokenClient as Sep41Client;
    vec![
        Invariant::with_message("token_b.sep41.no_negative_balance", |s: &AmmSystem<B>| {
            let v = view_b(s);
            let c = Sep41Client::new(&v.env, &v.token);
            for (i, h) in v.holders.iter().enumerate() {
                let b = c.balance(h);
                if b < 0 {
                    return Err(format!("holder {i} has negative balance {b}"));
                }
            }
            Ok(())
        }),
        Invariant::with_message("token_b.sep41.no_negative_allowance", |s: &AmmSystem<B>| {
            let v = view_b(s);
            let c = Sep41Client::new(&v.env, &v.token);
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
        Invariant::with_message("token_b.sep41.supply_accounting", |s: &AmmSystem<B>| {
            let v = view_b(s);
            let Some(supply) = v.total_supply else {
                return Ok(());
            };
            let c = Sep41Client::new(&v.env, &v.token);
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

impl<B: Build> Harness for AmmSystem<B> {
    fn setup(env: &Env) -> Self {
        env.mock_all_auths();
        let admin = Address::generate(env);
        let a = B::token(env, &admin);
        let b = B::token(env, &admin);
        let amm = B::amm(env, &a, &b);
        let users: Vec<Address> = (0..Self::ACTORS).map(|_| Address::generate(env)).collect();
        let token_a = TokenClient::new(env, &a);
        let token_b = TokenClient::new(env, &b);
        for user in &users {
            token_a.mint(user, &FUNDS);
            token_b.mint(user, &FUNDS);
        }
        AmmSystem {
            env: env.clone(),
            token_a,
            token_b,
            amm: AmmClient::new(env, &amm),
            users,
            previous: Cell::new(Pool {
                reserve_a: 0,
                reserve_b: 0,
                total_shares: 0,
            }),
            build: PhantomData,
        }
    }

    fn actions() -> Vec<Action<Self>> {
        vec![
            action!(
                "deposit",
                |s: Self, who: Actor, a: Amount<1, 100_000>, b: Amount<1, 100_000>| {
                    s.amm.try_deposit(&s.users[who.index()], &a.0, &b.0)
                }
            )
            .expect_errors(&[AmmError::ZeroOutput as u32]),
            // Withdraw a percentage of the caller's shares, so most calls are meaningful.
            action!(
                "withdraw",
                |s: Self, who: Actor, percent: Amount<1, 100>| {
                    let user = &s.users[who.index()];
                    let shares = s.amm.shares(user) * percent.0 / 100;
                    s.amm.try_withdraw(user, &shares)
                }
            )
            .expect_errors(&[AmmError::BadAmount as u32]),
            action!(
                "swap",
                |s: Self, who: Actor, a_to_b: bool, amt: Amount<1, 10_000>| {
                    s.amm.try_swap(&s.users[who.index()], &a_to_b, &amt.0)
                }
            )
            .expect_errors(&[AmmError::ZeroOutput as u32, AmmError::EmptyPool as u32]),
        ]
    }

    fn invariants() -> Vec<Invariant<Self>> {
        let mut invariants = vec![
            invariant!("reserves match token balances", |s: Self| {
                let pool = s.amm.pool();
                pool.reserve_a == s.token_a.balance(&s.amm.address)
                    && pool.reserve_b == s.token_b.balance(&s.amm.address)
            }),
            invariant!("shares sum to total shares", |s: Self| {
                let sum: i128 = s.users.iter().map(|u| s.amm.shares(u)).sum();
                sum == s.amm.pool().total_shares
            }),
            // reserve_a * reserve_b / total_shares^2 must never go down: swaps pay a fee
            // and every rounding must favour the pool.
            Invariant::<Self>::with_message("share value never decreases", |s: &Self| {
                let now = s.amm.pool();
                let before = s.previous.replace(now);
                if before.total_shares == 0 || now.total_shares == 0 {
                    return Ok(());
                }
                let value_now =
                    now.reserve_a * now.reserve_b * before.total_shares * before.total_shares;
                let value_before =
                    before.reserve_a * before.reserve_b * now.total_shares * now.total_shares;
                if value_now >= value_before {
                    Ok(())
                } else {
                    Err(format!("pool went from {before:?} to {now:?}"))
                }
            }),
        ];
        invariants.extend(sep41::invariants(view_a::<B>));
        invariants.extend(token_b_invariants::<B>());
        invariants
    }
}
