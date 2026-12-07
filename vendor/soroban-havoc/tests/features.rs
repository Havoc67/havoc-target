//! Budget limits, built-in ledger actions and the SEP-41 pack against the real Stellar
//! Asset Contract.

use havoc::prelude::*;
use havoc::sep41::{self, TokenView};
use havoc::FailureKind;
use soroban_sdk::testutils::Address as _;
use soroban_sdk::token::{StellarAssetClient, TokenClient};
use std::cell::Cell;

/// A Stellar Asset Contract with the supply tracked by the harness (SEP-41 has no
/// `total_supply`).
struct Sac {
    env: Env,
    token: Address,
    users: Vec<Address>,
    supply: Cell<i128>,
}

fn view(s: &Sac) -> TokenView {
    TokenView {
        env: s.env.clone(),
        token: s.token.clone(),
        holders: s.users.clone(),
        total_supply: Some(s.supply.get()),
        closed_world: true,
    }
}

impl Harness for Sac {
    fn setup(env: &Env) -> Self {
        env.mock_all_auths();
        let admin = Address::generate(env);
        let token = env.register_stellar_asset_contract_v2(admin).address();
        Sac {
            env: env.clone(),
            token,
            users: (0..Self::ACTORS).map(|_| Address::generate(env)).collect(),
            supply: Cell::new(0),
        }
    }

    fn actions() -> Vec<Action<Self>> {
        vec![
            action!("mint", |s: Self, to: Actor, amt: Amount<1, 1_000>| {
                let result = StellarAssetClient::new(&s.env, &s.token)
                    .try_mint(&s.users[to.index()], &amt.0);
                if matches!(result, Ok(Ok(()))) {
                    s.supply.set(s.supply.get() + amt.0);
                }
                result
            }),
            action!("burn", |s: Self, from: Actor, amt: Amount<1, 1_000>| {
                let result =
                    TokenClient::new(&s.env, &s.token).try_burn(&s.users[from.index()], &amt.0);
                if matches!(result, Ok(Ok(()))) {
                    s.supply.set(s.supply.get() - amt.0);
                }
                result
            }),
            havoc::advance_ledger(|s: &Self| &s.env),
            havoc::advance_time(|s: &Self| &s.env),
        ]
    }

    fn invariants() -> Vec<Invariant<Self>> {
        sep41::invariants(view)
    }
}

fn config() -> Config {
    Config {
        runs: 100,
        depth: 20,
        seed: Some(3),
        ..Config::default()
    }
}

#[test]
fn stellar_asset_contract_satisfies_the_sep41_pack() {
    let stats = havoc::run::<Sac>(config());
    assert!(stats.rejected > 0, "burning more than held is rejected");
}

#[test]
fn reports_a_local_budget_limit() {
    let limited = Config {
        max_cpu_instructions: Some(1),
        ..config()
    };
    let failure = havoc::check::<Sac>(limited).expect_err("the cost exceeds the test budget");
    assert!(matches!(failure.kind, FailureKind::Budget { .. }));
    assert!(failure.step_index.is_some());
}
