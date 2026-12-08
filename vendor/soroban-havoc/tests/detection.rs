//! Havoc must find planted bugs, report a seed that regenerates them, shrink the failing
//! sequence and replay it. Each harness below drives a small vault contract that has one
//! deliberate bug.

use havoc::prelude::*;
use havoc::FailureKind;
use soroban_sdk::testutils::Address as _;
use soroban_sdk::{contract, contracterror, contractimpl, contracttype, panic_with_error};

#[contracttype]
#[derive(Clone)]
enum Key {
    Total,
    Balance(Address),
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq)]
#[repr(u32)]
enum VaultError {
    Insufficient = 1,
}

/// A vault with three planted bugs:
/// * `transfer` to yourself credits the amount without debiting it (breaks accounting),
/// * `fee` divides by the caller's balance (traps at zero),
/// * `withdraw` rejects overdrafts with error 1 (unexpected if the harness lists no errors).
#[contract]
struct Vault;

fn balance(env: &Env, who: &Address) -> i128 {
    env.storage()
        .persistent()
        .get(&Key::Balance(who.clone()))
        .unwrap_or(0)
}

fn set_balance(env: &Env, who: &Address, v: i128) {
    env.storage()
        .persistent()
        .set(&Key::Balance(who.clone()), &v);
}

fn total(env: &Env) -> i128 {
    env.storage().instance().get(&Key::Total).unwrap_or(0)
}

#[contractimpl]
impl Vault {
    pub fn deposit(env: Env, who: Address, amount: i128) {
        set_balance(&env, &who, balance(&env, &who) + amount);
        env.storage()
            .instance()
            .set(&Key::Total, &(total(&env) + amount));
    }

    pub fn withdraw(env: Env, who: Address, amount: i128) {
        let b = balance(&env, &who);
        if b < amount {
            panic_with_error!(&env, VaultError::Insufficient);
        }
        set_balance(&env, &who, b - amount);
        env.storage()
            .instance()
            .set(&Key::Total, &(total(&env) - amount));
    }

    pub fn transfer(env: Env, from: Address, to: Address, amount: i128) {
        let (fb, tb) = (balance(&env, &from), balance(&env, &to));
        if fb < amount {
            panic_with_error!(&env, VaultError::Insufficient);
        }
        // Bug: both balances are read before either is written.
        set_balance(&env, &from, fb - amount);
        set_balance(&env, &to, tb + amount);
    }

    pub fn fee(env: Env, who: Address) -> i128 {
        // Bug: no zero check.
        1_000 / balance(&env, &who)
    }

    pub fn balance(env: Env, who: Address) -> i128 {
        balance(&env, &who)
    }

    pub fn total(env: Env) -> i128 {
        total(&env)
    }
}

/// `MODE` selects which bug the harness can reach: 0 accounting, 1 trap, 2 unexpected error.
struct VaultSystem<const MODE: u8> {
    vault: VaultClient<'static>,
    users: Vec<Address>,
}

impl<const MODE: u8> Harness for VaultSystem<MODE> {
    fn setup(env: &Env) -> Self {
        let id = env.register(Vault, ());
        VaultSystem {
            vault: VaultClient::new(env, &id),
            users: (0..Self::ACTORS).map(|_| Address::generate(env)).collect(),
        }
    }

    fn actions() -> Vec<Action<Self>> {
        let mut actions = vec![action!(
            "deposit",
            |s: Self, who: Actor, amt: Amount<1, 1_000>| {
                s.vault.try_deposit(&s.users[who.index()], &amt.0)
            }
        )];
        match MODE {
            0 => actions.push(
                action!(
                    "transfer",
                    |s: Self, from: Actor, to: Actor, amt: Amount<1, 1_000>| {
                        s.vault
                            .try_transfer(&s.users[from.index()], &s.users[to.index()], &amt.0)
                    }
                )
                .expect_errors(&[VaultError::Insufficient as u32]),
            ),
            1 => actions.push(action!("fee", |s: Self, who: Actor| {
                s.vault.try_fee(&s.users[who.index()])
            })),
            _ => actions.push(
                action!("withdraw", |s: Self, who: Actor, amt: Amount<1, 1_000>| {
                    s.vault.try_withdraw(&s.users[who.index()], &amt.0)
                })
                .expect_errors(&[]),
            ),
        }
        actions
    }

    fn invariants() -> Vec<Invariant<Self>> {
        vec![invariant!("balances sum to total", |s: Self| {
            s.users.iter().map(|u| s.vault.balance(u)).sum::<i128>() == s.vault.total()
        })]
    }
}

fn config(seed: u64) -> Config {
    Config {
        runs: 200,
        depth: 30,
        seed: Some(seed),
        ..Config::default()
    }
}

#[test]
fn finds_and_shrinks_an_accounting_bug() {
    let failure = havoc::check::<VaultSystem<0>>(config(11)).expect_err("self-transfer bug");
    assert!(
        matches!(&failure.kind, FailureKind::Invariant { name, .. } if name == "balances sum to total"),
        "{failure}"
    );
    // A deposit and a self-transfer are enough; shrinking must get there.
    assert_eq!(failure.steps.len(), 2, "{failure}");
    assert_eq!(failure.steps[0].action, "deposit");
    assert_eq!(failure.steps[1].action, "transfer");
    assert_eq!(failure.step_index, Some(1));
    let report = failure.to_string();
    println!("{report}");
    assert!(report.contains("replay: HAVOC_SEED="), "{report}");
    assert!(report.contains("Step::new(\"transfer\""), "{report}");
}

#[test]
fn the_reported_seed_regenerates_the_failure() {
    let first = havoc::check::<VaultSystem<0>>(config(5)).expect_err("bug");
    let again = havoc::check::<VaultSystem<0>>(Config {
        runs: 1,
        seed: Some(first.seed),
        shrink: false,
        ..config(0)
    })
    .expect_err("same seed, same bug");
    assert_eq!(again.run_index, 0);
    assert!(again.kind.same_as_report(&first.kind));
    assert!(again.steps.len() >= first.steps.len());
}

#[test]
fn runs_are_deterministic_for_a_seed() {
    let a = havoc::check::<VaultSystem<0>>(config(42)).expect_err("bug");
    let b = havoc::check::<VaultSystem<0>>(config(42)).expect_err("bug");
    assert_eq!(a.seed, b.seed);
    assert_eq!(a.steps, b.steps);
}

#[test]
fn printed_steps_replay_as_a_regression_test() {
    let failure = havoc::check::<VaultSystem<0>>(config(3)).expect_err("bug");
    let replayed = havoc::replay::<VaultSystem<0>>(&Config::default(), &failure.steps)
        .expect_err("the shrunk sequence still fails");
    assert_eq!(replayed.kind, failure.kind);

    // A hand-written sequence without the self-transfer passes.
    let ok = havoc::replay::<VaultSystem<0>>(
        &Config::default(),
        &[
            Step::new("deposit", vec![Arg::Actor(0), Arg::Int(10)]),
            Step::new("transfer", vec![Arg::Actor(0), Arg::Actor(1), Arg::Int(4)]),
        ],
    )
    .expect("transfer between distinct users keeps the books");
    assert_eq!(ok.steps, 2);
}

#[test]
fn reports_a_trap_as_a_finding() {
    let failure = havoc::check::<VaultSystem<1>>(config(1)).expect_err("division by zero");
    assert!(
        matches!(&failure.kind, FailureKind::Trap { action, .. } if action == "fee"),
        "{failure}"
    );
    // A fee on an empty balance traps on its own.
    assert_eq!(failure.steps.len(), 1, "{failure}");
}

#[test]
fn reports_an_error_outside_the_expected_list() {
    let failure = havoc::check::<VaultSystem<2>>(config(1)).expect_err("overdraft");
    assert_eq!(
        failure.kind,
        FailureKind::UnexpectedError {
            action: "withdraw".into(),
            code: Some(VaultError::Insufficient as u32),
        },
        "{failure}"
    );
}

#[test]
fn without_shrinking_the_full_prefix_is_kept() {
    let failure = havoc::check::<VaultSystem<0>>(Config {
        shrink: false,
        ..config(11)
    })
    .expect_err("bug");
    assert_eq!(failure.steps.len(), failure.step_index.unwrap() + 1);
}

/// Helper so the seed test reads naturally.
trait SameAs {
    fn same_as_report(&self, other: &Self) -> bool;
}

impl SameAs for FailureKind {
    fn same_as_report(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// A contract without a `#[contracterror]` type: its client reports failures as
/// `soroban_sdk::Error`, so a panic arrives as a host error rather than `InvokeError::Abort`.
#[contract]
struct Divider;

#[contractimpl]
impl Divider {
    pub fn div(_env: Env, a: i128, b: i128) -> i128 {
        a / b
    }
}

struct DividerSystem {
    divider: DividerClient<'static>,
}

impl Harness for DividerSystem {
    fn setup(env: &Env) -> Self {
        DividerSystem {
            divider: DividerClient::new(env, &env.register(Divider, ())),
        }
    }

    fn actions() -> Vec<Action<Self>> {
        vec![action!(
            "div",
            |s: Self, a: Amount<0, 10>, b: Amount<0, 3>| { s.divider.try_div(&a.0, &b.0) }
        )]
    }

    fn invariants() -> Vec<Invariant<Self>> {
        Vec::new()
    }
}

#[test]
fn a_panic_reported_as_a_host_error_is_a_trap_not_a_rejection() {
    let failure = havoc::check::<DividerSystem>(config(1)).expect_err("division by zero");
    assert!(
        matches!(&failure.kind, FailureKind::Trap { action, .. } if action == "div"),
        "{failure}"
    );
    assert_eq!(failure.steps.len(), 1);
    assert_eq!(failure.steps[0].args[1], Arg::Int(0));
}
