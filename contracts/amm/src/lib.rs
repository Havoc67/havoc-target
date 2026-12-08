//! A two-asset constant-product pool with a 0.3% fee, used as a fuzzing target.
//! Example code: do not deploy it with real value.
//!
#![no_std]

use soroban_sdk::{
    contract, contracterror, contractimpl, contracttype, panic_with_error, token::TokenClient,
    Address, Env,
};

#[contracttype]
#[derive(Clone)]
pub enum DataKey {
    TokenA,
    TokenB,
    Pool,
    Shares(Address),
    Lock(Address),
}

/// Locked liquidity shares held by a user until `unlock_ledger`.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShareLock {
    pub shares: i128,
    pub unlock_ledger: u32,
}

/// Reserves and outstanding liquidity shares.
#[contracttype]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Pool {
    pub reserve_a: i128,
    pub reserve_b: i128,
    pub total_shares: i128,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum AmmError {
    BadAmount = 1,
    InsufficientShares = 2,
    ZeroOutput = 3,
    EmptyPool = 4,
    Overflow = 5,
    SharesLocked = 6,
}

/// Ledgers (about seven days at five seconds per ledger) that the instance and share
/// entries stay live after they are written.
const TTL: u32 = 120_960;
/// Extend an entry once its remaining lifetime drops below this many ledgers.
const TTL_THRESHOLD: u32 = TTL - 17_280;

#[contract]
pub struct Amm;

fn mul(env: &Env, a: i128, b: i128) -> i128 {
    match a.checked_mul(b) {
        Some(v) => v,
        None => panic_with_error!(env, AmmError::Overflow),
    }
}

fn add(env: &Env, a: i128, b: i128) -> i128 {
    match a.checked_add(b) {
        Some(v) => v,
        None => panic_with_error!(env, AmmError::Overflow),
    }
}

fn isqrt(n: i128) -> i128 {
    if n < 2 {
        return n;
    }
    let mut x = n;
    let mut y = x / 2 + 1;
    while y < x {
        x = y;
        y = (x + n / x) / 2;
    }
    x
}

fn token(env: &Env, key: DataKey) -> TokenClient<'_> {
    let address: Address = env.storage().instance().get(&key).unwrap();
    TokenClient::new(env, &address)
}

fn read_pool(env: &Env) -> Pool {
    env.storage().instance().get(&DataKey::Pool).unwrap()
}

fn write_pool(env: &Env, pool: &Pool) {
    env.storage().instance().set(&DataKey::Pool, pool);
    env.storage().instance().extend_ttl(TTL_THRESHOLD, TTL);
}

fn read_shares(env: &Env, who: &Address) -> i128 {
    env.storage()
        .persistent()
        .get(&DataKey::Shares(who.clone()))
        .unwrap_or(0)
}

fn write_shares(env: &Env, who: &Address, shares: i128) {
    let key = DataKey::Shares(who.clone());
    env.storage().persistent().set(&key, &shares);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, TTL);
}

fn read_lock(env: &Env, who: &Address) -> Option<ShareLock> {
    env.storage().persistent().get(&DataKey::Lock(who.clone()))
}

fn write_lock(env: &Env, who: &Address, lock: &ShareLock) {
    let key = DataKey::Lock(who.clone());
    env.storage().persistent().set(&key, lock);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, TTL);
}

fn active_locked_shares(env: &Env, who: &Address) -> i128 {
    match read_lock(env, who) {
        Some(lock) if env.ledger().sequence() < lock.unlock_ledger => lock.shares,
        _ => 0,
    }
}

fn deposit_inner(env: &Env, from: &Address, amount_a: i128, amount_b: i128) -> i128 {
    from.require_auth();
    if amount_a <= 0 || amount_b <= 0 {
        panic_with_error!(env, AmmError::BadAmount);
    }
    let mut pool = read_pool(env);
    let shares = if pool.total_shares == 0 {
        isqrt(mul(env, amount_a, amount_b))
    } else {
        let by_a = mul(env, amount_a, pool.total_shares) / pool.reserve_a;
        let by_b = mul(env, amount_b, pool.total_shares) / pool.reserve_b;
        by_a.min(by_b)
    };
    if shares == 0 {
        panic_with_error!(env, AmmError::ZeroOutput);
    }
    let this = env.current_contract_address();
    token(env, DataKey::TokenA).transfer(from, &this, &amount_a);
    token(env, DataKey::TokenB).transfer(from, &this, &amount_b);
    pool.reserve_a = add(env, pool.reserve_a, amount_a);
    pool.reserve_b = add(env, pool.reserve_b, amount_b);
    pool.total_shares = add(env, pool.total_shares, shares);
    write_pool(env, &pool);
    write_shares(env, from, add(env, read_shares(env, from), shares));
    shares
}

#[contractimpl]
impl Amm {
    pub fn __constructor(env: Env, token_a: Address, token_b: Address) {
        env.storage().instance().set(&DataKey::TokenA, &token_a);
        env.storage().instance().set(&DataKey::TokenB, &token_b);
        write_pool(
            &env,
            &Pool {
                reserve_a: 0,
                reserve_b: 0,
                total_shares: 0,
            },
        );
    }

    /// Adds liquidity and returns the shares minted. The first depositor sets the price;
    /// later deposits are credited at the worse of the two ratios.
    pub fn deposit(env: Env, from: Address, amount_a: i128, amount_b: i128) -> i128 {
        deposit_inner(&env, &from, amount_a, amount_b)
    }

    /// Adds liquidity and locks the newly minted shares for `ledgers` ledgers.
    pub fn deposit_locked(
        env: Env,
        from: Address,
        amount_a: i128,
        amount_b: i128,
        ledgers: u32,
    ) -> i128 {
        let shares = deposit_inner(&env, &from, amount_a, amount_b);
        if ledgers > 0 {
            let now = env.ledger().sequence();
            let requested_unlock = now.saturating_add(ledgers);
            let (prev_locked, prev_unlock) = match read_lock(&env, &from) {
                Some(lock) if now < lock.unlock_ledger => (lock.shares, lock.unlock_ledger),
                _ => (0, 0),
            };
            write_lock(
                &env,
                &from,
                &ShareLock {
                    shares: add(&env, prev_locked, shares),
                    unlock_ledger: requested_unlock.max(prev_unlock),
                },
            );
        }
        shares
    }

    /// Burns `shares` and returns the amounts of both assets paid out (rounded down).
    pub fn withdraw(env: Env, from: Address, shares: i128) -> (i128, i128) {
        from.require_auth();
        if shares <= 0 {
            panic_with_error!(&env, AmmError::BadAmount);
        }
        let held = read_shares(&env, &from);
        if held < shares {
            panic_with_error!(&env, AmmError::InsufficientShares);
        }
        let unlocked = held - active_locked_shares(&env, &from);
        if shares > unlocked {
            panic_with_error!(&env, AmmError::SharesLocked);
        }
        let mut pool = read_pool(&env);
        let out_a = mul(&env, shares, pool.reserve_a) / pool.total_shares;
        let out_b = mul(&env, shares, pool.reserve_b) / pool.total_shares;
        pool.reserve_a -= out_a;
        pool.reserve_b -= out_b;
        pool.total_shares -= shares;
        write_pool(&env, &pool);
        write_shares(&env, &from, held - shares);
        let this = env.current_contract_address();
        token(&env, DataKey::TokenA).transfer(&this, &from, &out_a);
        token(&env, DataKey::TokenB).transfer(&this, &from, &out_b);
        (out_a, out_b)
    }

    /// Sells `amount_in` of token A (`a_to_b = true`) or token B and returns the amount
    /// of the other token received.
    pub fn swap(env: Env, from: Address, a_to_b: bool, amount_in: i128) -> i128 {
        from.require_auth();
        if amount_in <= 0 {
            panic_with_error!(&env, AmmError::BadAmount);
        }
        let mut pool = read_pool(&env);
        if pool.total_shares == 0 {
            panic_with_error!(&env, AmmError::EmptyPool);
        }
        let (reserve_in, reserve_out) = if a_to_b {
            (pool.reserve_a, pool.reserve_b)
        } else {
            (pool.reserve_b, pool.reserve_a)
        };
        let in_after_fee = mul(&env, amount_in, 997);
        let numerator = mul(&env, in_after_fee, reserve_out);
        let denominator = add(&env, mul(&env, reserve_in, 1000), in_after_fee);
        let amount_out = numerator / denominator;
        if amount_out == 0 {
            panic_with_error!(&env, AmmError::ZeroOutput);
        }
        let new_in = add(&env, reserve_in, amount_in);
        let new_out = reserve_out - amount_out;
        if a_to_b {
            (pool.reserve_a, pool.reserve_b) = (new_in, new_out);
        } else {
            (pool.reserve_b, pool.reserve_a) = (new_in, new_out);
        }
        write_pool(&env, &pool);
        let (key_in, key_out) = if a_to_b {
            (DataKey::TokenA, DataKey::TokenB)
        } else {
            (DataKey::TokenB, DataKey::TokenA)
        };
        let this = env.current_contract_address();
        token(&env, key_in).transfer(&from, &this, &amount_in);
        token(&env, key_out).transfer(&this, &from, &amount_out);
        amount_out
    }

    /// Current reserves and share supply.
    pub fn pool(env: Env) -> Pool {
        read_pool(&env)
    }

    /// Liquidity shares held by `who`.
    pub fn shares(env: Env, who: Address) -> i128 {
        read_shares(&env, &who)
    }

    /// Currently unlocked (withdrawable) liquidity shares held by `who`.
    pub fn unlocked_shares(env: Env, who: Address) -> i128 {
        read_shares(&env, &who) - active_locked_shares(&env, &who)
    }
}
