//! A minimal SEP-41 token used as a fuzzing target. It adds `mint` and `total_supply`
//! so supply accounting can be checked. Example code: do not deploy it with real value.
//!
#![no_std]

use soroban_sdk::{
    contract, contracterror, contractevent, contractimpl, contracttype, panic_with_error,
    token::TokenInterface, Address, Env, MuxedAddress, String,
};

/// Ledgers (about seven days at five seconds per ledger) that balance entries and the
/// contract instance stay live after they are written.
const BALANCE_TTL: u32 = 120_960;
/// Extend an entry once its remaining lifetime drops below this many ledgers.
const TTL_THRESHOLD: u32 = BALANCE_TTL - 17_280;

#[contracttype]
#[derive(Clone)]
pub enum DataKey {
    Admin,
    TotalSupply,
    Balance(Address),
    Allowance(Address, Address),
}

#[contracttype]
#[derive(Clone)]
pub struct Allowance {
    pub amount: i128,
    pub live_until_ledger: u32,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
pub enum TokenError {
    NegativeAmount = 1,
    InsufficientBalance = 2,
    InsufficientAllowance = 3,
    BadExpiration = 4,
    Overflow = 5,
}

#[contractevent(topics = ["approve"], data_format = "vec")]
pub struct Approve {
    #[topic]
    pub from: Address,
    #[topic]
    pub spender: Address,
    pub amount: i128,
    pub live_until_ledger: u32,
}

#[contractevent(topics = ["transfer"], data_format = "map")]
pub struct Transfer {
    #[topic]
    pub from: Address,
    #[topic]
    pub to: Address,
    pub to_muxed_id: Option<u64>,
    pub amount: i128,
}

#[contractevent(topics = ["mint"], data_format = "single-value")]
pub struct Mint {
    #[topic]
    pub to: Address,
    pub amount: i128,
}

#[contractevent(topics = ["burn"], data_format = "single-value")]
pub struct Burn {
    #[topic]
    pub from: Address,
    pub amount: i128,
}

#[contract]
pub struct Token;

fn require_non_negative(env: &Env, amount: i128) {
    if amount < 0 {
        panic_with_error!(env, TokenError::NegativeAmount);
    }
}

fn read_balance(env: &Env, id: &Address) -> i128 {
    env.storage()
        .persistent()
        .get(&DataKey::Balance(id.clone()))
        .unwrap_or(0)
}

fn write_balance(env: &Env, id: &Address, amount: i128) {
    let key = DataKey::Balance(id.clone());
    env.storage().persistent().set(&key, &amount);
    env.storage()
        .persistent()
        .extend_ttl(&key, TTL_THRESHOLD, BALANCE_TTL);
}

/// Keeps the contract instance (admin and total supply) live while the token is used.
fn bump_instance(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(TTL_THRESHOLD, BALANCE_TTL);
}

fn debit(env: &Env, from: &Address, amount: i128) {
    let balance = read_balance(env, from);
    if balance < amount {
        panic_with_error!(env, TokenError::InsufficientBalance);
    }
    write_balance(env, from, balance - amount);
}

fn credit(env: &Env, to: &Address, amount: i128) {
    let Some(balance) = read_balance(env, to).checked_add(amount) else {
        panic_with_error!(env, TokenError::Overflow);
    };
    write_balance(env, to, balance);
}

fn read_supply(env: &Env) -> i128 {
    env.storage()
        .instance()
        .get(&DataKey::TotalSupply)
        .unwrap_or(0)
}

fn write_supply(env: &Env, supply: i128) {
    env.storage().instance().set(&DataKey::TotalSupply, &supply);
    bump_instance(env);
}

fn read_allowance(env: &Env, from: &Address, spender: &Address) -> Allowance {
    let key = DataKey::Allowance(from.clone(), spender.clone());
    match env.storage().temporary().get::<_, Allowance>(&key) {
        Some(a) if a.live_until_ledger >= env.ledger().sequence() => a,
        _ => Allowance {
            amount: 0,
            live_until_ledger: 0,
        },
    }
}

fn write_allowance(env: &Env, from: &Address, spender: &Address, allowance: Allowance) {
    let key = DataKey::Allowance(from.clone(), spender.clone());
    env.storage().temporary().set(&key, &allowance);
    if allowance.amount > 0 {
        let ttl = allowance.live_until_ledger - env.ledger().sequence();
        env.storage().temporary().extend_ttl(&key, ttl, ttl);
    }
}

fn spend_allowance(env: &Env, from: &Address, spender: &Address, amount: i128) {
    let allowance = read_allowance(env, from, spender);
    if allowance.amount < amount {
        panic_with_error!(env, TokenError::InsufficientAllowance);
    }
    if amount > 0 {
        write_allowance(
            env,
            from,
            spender,
            Allowance {
                amount: allowance.amount - amount,
                live_until_ledger: allowance.live_until_ledger,
            },
        );
    }
}

#[contractimpl]
impl Token {
    pub fn __constructor(env: Env, admin: Address) {
        env.storage().instance().set(&DataKey::Admin, &admin);
        write_supply(&env, 0);
    }

    /// Creates `amount` new tokens for `to`. Requires the admin's authorization.
    pub fn mint(env: Env, to: Address, amount: i128) {
        let admin: Address = env.storage().instance().get(&DataKey::Admin).unwrap();
        admin.require_auth();
        require_non_negative(&env, amount);
        let Some(supply) = read_supply(&env).checked_add(amount) else {
            panic_with_error!(&env, TokenError::Overflow);
        };
        write_supply(&env, supply);
        credit(&env, &to, amount);
        Mint { to, amount }.publish(&env);
    }

    /// Sum of all balances (not part of SEP-41).
    pub fn total_supply(env: Env) -> i128 {
        read_supply(&env)
    }
}

#[contractimpl]
impl TokenInterface for Token {
    fn allowance(env: Env, from: Address, spender: Address) -> i128 {
        read_allowance(&env, &from, &spender).amount
    }

    fn approve(env: Env, from: Address, spender: Address, amount: i128, live_until_ledger: u32) {
        from.require_auth();
        bump_instance(&env);
        require_non_negative(&env, amount);
        if amount > 0
            && (live_until_ledger < env.ledger().sequence()
                || live_until_ledger > env.ledger().max_live_until_ledger())
        {
            panic_with_error!(&env, TokenError::BadExpiration);
        }
        write_allowance(
            &env,
            &from,
            &spender,
            Allowance {
                amount,
                live_until_ledger,
            },
        );
        Approve {
            from,
            spender,
            amount,
            live_until_ledger,
        }
        .publish(&env);
    }

    fn balance(env: Env, id: Address) -> i128 {
        read_balance(&env, &id)
    }

    fn transfer(env: Env, from: Address, to: MuxedAddress, amount: i128) {
        from.require_auth();
        bump_instance(&env);
        require_non_negative(&env, amount);
        let to_muxed_id = to.id();
        let to = to.address();
        debit(&env, &from, amount);
        credit(&env, &to, amount);
        Transfer {
            from,
            to,
            to_muxed_id,
            amount,
        }
        .publish(&env);
    }

    fn transfer_from(env: Env, spender: Address, from: Address, to: Address, amount: i128) {
        spender.require_auth();
        bump_instance(&env);
        require_non_negative(&env, amount);
        spend_allowance(&env, &from, &spender, amount);
        debit(&env, &from, amount);
        credit(&env, &to, amount);
        Transfer {
            from,
            to,
            to_muxed_id: None,
            amount,
        }
        .publish(&env);
    }

    fn burn(env: Env, from: Address, amount: i128) {
        from.require_auth();
        require_non_negative(&env, amount);
        debit(&env, &from, amount);
        write_supply(&env, read_supply(&env) - amount);
        Burn { from, amount }.publish(&env);
    }

    fn burn_from(env: Env, spender: Address, from: Address, amount: i128) {
        spender.require_auth();
        require_non_negative(&env, amount);
        spend_allowance(&env, &from, &spender, amount);
        debit(&env, &from, amount);
        write_supply(&env, read_supply(&env) - amount);
        Burn { from, amount }.publish(&env);
    }

    fn decimals(_env: Env) -> u32 {
        7
    }

    fn name(env: Env) -> String {
        String::from_str(&env, "Havoc Target Token")
    }

    fn symbol(env: Env) -> String {
        String::from_str(&env, "HVC")
    }
}
