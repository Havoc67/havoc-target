//! The AMM harness must catch a realistic bug. `LeakyAmm` is the fixture pool with one
//! change: `withdraw` rounds payouts up instead of down, so every partial withdrawal takes a
//! little more than its share and the value of the remaining shares falls.

use havoc::{Config, FailureKind};
use havoc_target_amm::{AmmError, Pool};
use havoc_target_harnesses::{AmmSystem, Build, Native};
use soroban_sdk::{
    contract, contractimpl, contracttype, panic_with_error, token::TokenClient, Address, Env,
};

#[contracttype]
#[derive(Clone)]
enum Key {
    TokenA,
    TokenB,
    Pool,
    Shares(Address),
}

#[contract]
struct LeakyAmm;

fn pool(env: &Env) -> Pool {
    env.storage().instance().get(&Key::Pool).unwrap()
}

fn token(env: &Env, key: Key) -> TokenClient<'_> {
    TokenClient::new(
        env,
        &env.storage().instance().get::<_, Address>(&key).unwrap(),
    )
}

fn shares(env: &Env, who: &Address) -> i128 {
    env.storage()
        .persistent()
        .get(&Key::Shares(who.clone()))
        .unwrap_or(0)
}

fn isqrt(n: i128) -> i128 {
    if n < 2 {
        return n;
    }
    let (mut x, mut y) = (n, n / 2 + 1);
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

#[contractimpl]
impl LeakyAmm {
    pub fn __constructor(env: Env, token_a: Address, token_b: Address) {
        env.storage().instance().set(&Key::TokenA, &token_a);
        env.storage().instance().set(&Key::TokenB, &token_b);
        env.storage().instance().set(
            &Key::Pool,
            &Pool {
                reserve_a: 0,
                reserve_b: 0,
                total_shares: 0,
            },
        );
    }

    pub fn deposit(env: Env, from: Address, amount_a: i128, amount_b: i128) -> i128 {
        from.require_auth();
        if amount_a <= 0 || amount_b <= 0 {
            panic_with_error!(&env, AmmError::BadAmount);
        }
        let mut p = pool(&env);
        let minted = if p.total_shares == 0 {
            isqrt(amount_a * amount_b)
        } else {
            (amount_a * p.total_shares / p.reserve_a).min(amount_b * p.total_shares / p.reserve_b)
        };
        if minted == 0 {
            panic_with_error!(&env, AmmError::ZeroOutput);
        }
        let this = env.current_contract_address();
        token(&env, Key::TokenA).transfer(&from, &this, &amount_a);
        token(&env, Key::TokenB).transfer(&from, &this, &amount_b);
        p.reserve_a += amount_a;
        p.reserve_b += amount_b;
        p.total_shares += minted;
        env.storage().instance().set(&Key::Pool, &p);
        let key = Key::Shares(from.clone());
        env.storage()
            .persistent()
            .set(&key, &(shares(&env, &from) + minted));
        minted
    }

    pub fn withdraw(env: Env, from: Address, amount: i128) -> (i128, i128) {
        from.require_auth();
        if amount <= 0 {
            panic_with_error!(&env, AmmError::BadAmount);
        }
        let held = shares(&env, &from);
        if held < amount {
            panic_with_error!(&env, AmmError::InsufficientShares);
        }
        let mut p = pool(&env);
        // The planted bug: round up, in the caller's favour.
        let out_a = (amount * p.reserve_a + p.total_shares - 1) / p.total_shares;
        let out_b = (amount * p.reserve_b + p.total_shares - 1) / p.total_shares;
        p.reserve_a -= out_a;
        p.reserve_b -= out_b;
        p.total_shares -= amount;
        env.storage().instance().set(&Key::Pool, &p);
        env.storage()
            .persistent()
            .set(&Key::Shares(from.clone()), &(held - amount));
        let this = env.current_contract_address();
        token(&env, Key::TokenA).transfer(&this, &from, &out_a);
        token(&env, Key::TokenB).transfer(&this, &from, &out_b);
        (out_a, out_b)
    }

    pub fn swap(env: Env, _from: Address, _a_to_b: bool, _amount_in: i128) -> i128 {
        // Swaps are not needed to show the bug; reject them like an empty pool.
        panic_with_error!(&env, AmmError::EmptyPool)
    }

    pub fn pool(env: Env) -> Pool {
        pool(&env)
    }

    pub fn shares(env: Env, who: Address) -> i128 {
        shares(&env, &who)
    }
}

/// Native tokens with the leaky pool.
struct Leaky;

impl Build for Leaky {
    fn token(env: &Env, admin: &Address) -> Address {
        Native::token(env, admin)
    }

    fn amm(env: &Env, token_a: &Address, token_b: &Address) -> Address {
        env.register(LeakyAmm, (token_a, token_b))
    }
}

#[test]
fn havoc_finds_the_rounding_bug_and_shrinks_it() {
    let failure = havoc::check::<AmmSystem<Leaky>>(Config {
        runs: 100,
        depth: 40,
        seed: Some(1),
        ..Config::default()
    })
    .expect_err("rounding in the caller's favour must be found");
    assert!(
        matches!(&failure.kind, FailureKind::Invariant { name, .. } if name == "share value never decreases"),
        "{failure}"
    );
    assert!(failure.steps.len() <= 4, "not shrunk:\n{failure}");
    assert_eq!(
        failure.steps.last().unwrap().action,
        "withdraw",
        "{failure}"
    );
    println!("{failure}");
}

#[test]
fn the_healthy_pool_passes_the_same_campaign() {
    let stats = havoc::run::<AmmSystem>(Config {
        runs: 100,
        depth: 40,
        seed: Some(1),
        ..Config::default()
    });
    assert_eq!(stats.runs, 100);
}

/// A second planted-bug pool variant whose `swap` omits the 0.3% fee and rounds
/// output up, letting a single swap reduce `reserve_a * reserve_b / total_shares^2`.
#[contract]
struct FeeFreeAmm;

#[contractimpl]
impl FeeFreeAmm {
    pub fn __constructor(env: Env, token_a: Address, token_b: Address) {
        env.storage().instance().set(&Key::TokenA, &token_a);
        env.storage().instance().set(&Key::TokenB, &token_b);
        env.storage().instance().set(
            &Key::Pool,
            &Pool {
                reserve_a: 0,
                reserve_b: 0,
                total_shares: 0,
            },
        );
    }

    pub fn deposit(env: Env, from: Address, amount_a: i128, amount_b: i128) -> i128 {
        from.require_auth();
        if amount_a <= 0 || amount_b <= 0 {
            panic_with_error!(&env, AmmError::BadAmount);
        }
        let mut p = pool(&env);
        let minted = if p.total_shares == 0 {
            isqrt(amount_a * amount_b)
        } else {
            (amount_a * p.total_shares / p.reserve_a).min(amount_b * p.total_shares / p.reserve_b)
        };
        if minted == 0 {
            panic_with_error!(&env, AmmError::ZeroOutput);
        }
        let this = env.current_contract_address();
        token(&env, Key::TokenA).transfer(&from, &this, &amount_a);
        token(&env, Key::TokenB).transfer(&from, &this, &amount_b);
        p.reserve_a += amount_a;
        p.reserve_b += amount_b;
        p.total_shares += minted;
        env.storage().instance().set(&Key::Pool, &p);
        let key = Key::Shares(from.clone());
        env.storage()
            .persistent()
            .set(&key, &(shares(&env, &from) + minted));
        minted
    }

    pub fn withdraw(env: Env, from: Address, amount: i128) -> (i128, i128) {
        from.require_auth();
        if amount <= 0 {
            panic_with_error!(&env, AmmError::BadAmount);
        }
        let held = shares(&env, &from);
        if held < amount {
            panic_with_error!(&env, AmmError::InsufficientShares);
        }
        let mut p = pool(&env);
        let out_a = amount * p.reserve_a / p.total_shares;
        let out_b = amount * p.reserve_b / p.total_shares;
        p.reserve_a -= out_a;
        p.reserve_b -= out_b;
        p.total_shares -= amount;
        env.storage().instance().set(&Key::Pool, &p);
        env.storage()
            .persistent()
            .set(&Key::Shares(from.clone()), &(held - amount));
        let this = env.current_contract_address();
        token(&env, Key::TokenA).transfer(&this, &from, &out_a);
        token(&env, Key::TokenB).transfer(&this, &from, &out_b);
        (out_a, out_b)
    }

    pub fn swap(env: Env, from: Address, a_to_b: bool, amount_in: i128) -> i128 {
        from.require_auth();
        if amount_in <= 0 {
            panic_with_error!(&env, AmmError::BadAmount);
        }
        let mut p = pool(&env);
        if p.total_shares == 0 {
            panic_with_error!(&env, AmmError::EmptyPool);
        }
        let (reserve_in, reserve_out) = if a_to_b {
            (p.reserve_a, p.reserve_b)
        } else {
            (p.reserve_b, p.reserve_a)
        };
        // Planted bug: skip the 0.3% fee and round output up in the trader's favour.
        let denominator = reserve_in + amount_in;
        let amount_out = (amount_in * reserve_out + denominator - 1) / denominator;
        if amount_out == 0 {
            panic_with_error!(&env, AmmError::ZeroOutput);
        }
        let new_in = reserve_in + amount_in;
        let new_out = reserve_out - amount_out;
        if a_to_b {
            (p.reserve_a, p.reserve_b) = (new_in, new_out);
        } else {
            (p.reserve_b, p.reserve_a) = (new_in, new_out);
        }
        env.storage().instance().set(&Key::Pool, &p);
        let (key_in, key_out) = if a_to_b {
            (Key::TokenA, Key::TokenB)
        } else {
            (Key::TokenB, Key::TokenA)
        };
        let this = env.current_contract_address();
        token(&env, key_in).transfer(&from, &this, &amount_in);
        token(&env, key_out).transfer(&this, &from, &amount_out);
        amount_out
    }

    pub fn pool(env: Env) -> Pool {
        pool(&env)
    }

    pub fn shares(env: Env, who: Address) -> i128 {
        shares(&env, &who)
    }
}

/// Native tokens with the fee-free swap pool.
struct FeeFree;

impl Build for FeeFree {
    fn token(env: &Env, admin: &Address) -> Address {
        Native::token(env, admin)
    }

    fn amm(env: &Env, token_a: &Address, token_b: &Address) -> Address {
        env.register(FeeFreeAmm, (token_a, token_b))
    }
}

#[test]
fn havoc_finds_the_fee_free_swap_bug_and_shrinks_it() {
    let failure = havoc::check::<AmmSystem<FeeFree>>(Config {
        runs: 100,
        depth: 40,
        seed: Some(1),
        ..Config::default()
    })
    .expect_err("fee-free swap rounding in the trader's favour must be found");
    assert!(
        matches!(&failure.kind, FailureKind::Invariant { name, .. } if name == "share value never decreases"),
        "{failure}"
    );
    assert!(failure.steps.len() <= 3, "not shrunk:\n{failure}");
    assert_eq!(failure.steps.last().unwrap().action, "swap", "{failure}");
    println!("{failure}");
}
