//! Harness for the SEP-41 token.

use crate::{Build, Native};
use havoc::prelude::*;
use havoc::sep41::{self, TokenView};
use havoc_target_token::{TokenClient, TokenError};
use soroban_sdk::testutils::{Address as _, MuxedAddress as _};
use soroban_sdk::MuxedAddress;
use std::marker::PhantomData;

/// One token, an admin and three holders. `B` chooses native or compiled Wasm registration.
pub struct TokenSystem<B: Build = Native> {
    pub env: Env,
    pub token: TokenClient<'static>,
    pub users: Vec<Address>,
    build: PhantomData<B>,
}

fn view<B: Build>(s: &TokenSystem<B>) -> TokenView {
    TokenView {
        env: s.env.clone(),
        token: s.token.address.clone(),
        holders: s.users.clone(),
        total_supply: Some(s.token.total_supply()),
        // Only `users` ever receive tokens, so balances must sum to the supply exactly.
        closed_world: true,
    }
}

const BALANCE: u32 = TokenError::InsufficientBalance as u32;
const ALLOWANCE: u32 = TokenError::InsufficientAllowance as u32;

impl<B: Build> Harness for TokenSystem<B> {
    fn setup(env: &Env) -> Self {
        env.mock_all_auths();
        let admin = Address::generate(env);
        let id = B::token(env, &admin);
        TokenSystem {
            env: env.clone(),
            token: TokenClient::new(env, &id),
            users: (0..Self::ACTORS).map(|_| Address::generate(env)).collect(),
            build: PhantomData,
        }
    }

    fn actions() -> Vec<Action<Self>> {
        vec![
            action!("mint", |s: Self, to: Actor, amt: Amount<1, 1_000>| {
                s.token.try_mint(&s.users[to.index()], &amt.0)
            })
            .expect_errors(&[]),
            action!(
                "transfer",
                |s: Self, from: Actor, to: Actor, amt: Amount<1, 1_000>| {
                    s.token
                        .try_transfer(&s.users[from.index()], &s.users[to.index()], &amt.0)
                }
            )
            .expect_errors(&[BALANCE]),
            action!(
                "transfer_muxed",
                |s: Self, from: Actor, to: Actor, mux_id: u64, amt: Amount<1, 1_000>| {
                    let dest = MuxedAddress::new(s.users[to.index()].clone(), mux_id);
                    s.token.try_transfer(&s.users[from.index()], &dest, &amt.0)
                }
            )
            .expect_errors(&[BALANCE]),
            action!(
                "approve",
                |s: Self,
                 from: Actor,
                 spender: Actor,
                 amt: Amount<1, 1_000>,
                 ttl: Amount<0, 1_000>| {
                    let live_until = s.env.ledger().sequence() + ttl.0 as u32;
                    s.token.try_approve(
                        &s.users[from.index()],
                        &s.users[spender.index()],
                        &amt.0,
                        &live_until,
                    )
                }
            )
            .expect_errors(&[]),
            action!(
                "transfer_from",
                |s: Self, spender: Actor, from: Actor, to: Actor, amt: Amount<1, 1_000>| {
                    s.token.try_transfer_from(
                        &s.users[spender.index()],
                        &s.users[from.index()],
                        &s.users[to.index()],
                        &amt.0,
                    )
                }
            )
            .expect_errors(&[BALANCE, ALLOWANCE]),
            action!("burn", |s: Self, from: Actor, amt: Amount<1, 1_000>| {
                s.token.try_burn(&s.users[from.index()], &amt.0)
            })
            .expect_errors(&[BALANCE]),
            action!(
                "burn_from",
                |s: Self, spender: Actor, from: Actor, amt: Amount<1, 1_000>| {
                    s.token
                        .try_burn_from(&s.users[spender.index()], &s.users[from.index()], &amt.0)
                }
            )
            .expect_errors(&[BALANCE, ALLOWANCE]),
            havoc::advance_ledger(|s: &Self| &s.env),
        ]
    }

    fn invariants() -> Vec<Invariant<Self>> {
        sep41::invariants(view::<B>)
    }
}
