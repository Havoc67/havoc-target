use havoc::Config;
use havoc_target_harnesses::AmmSystem;

#[test]
fn local_fixture_matches_its_invariants() {
    let stats = havoc::run::<AmmSystem>(Config {
        runs: 100,
        depth: 40,
        seed: Some(1),
        ..Config::default()
    });
    assert_eq!(stats.runs, 100);
    assert!(stats.steps > stats.rejected);
}

#[test]
fn withdraw_fails_while_shares_locked_and_succeeds_after_unlock() {
    use havoc::Harness;
    use havoc_target_amm::AmmError;
    use soroban_sdk::testutils::Ledger;
    use soroban_sdk::Env;

    let env = Env::default();
    env.ledger().set_sequence_number(100);
    let s = AmmSystem::<havoc_target_harnesses::Native>::setup(&env);
    let lp = &s.users[0];

    let locked = s.amm.deposit_locked(lp, &10_000, &10_000, &50);
    assert!(locked > 0);
    assert_eq!(s.amm.shares(lp), locked);
    assert_eq!(s.amm.unlocked_shares(lp), 0);

    // One ledger before unlock (sequence 149 < 150): withdraw must fail with SharesLocked (#6)
    env.ledger().set_sequence_number(149);
    let res = s.amm.try_withdraw(lp, &locked);
    assert_eq!(
        res,
        Err(Ok(soroban_sdk::Error::from_contract_error(
            AmmError::SharesLocked as u32
        )))
    );

    // At unlock ledger (sequence 150): shares are unlocked and withdraw succeeds
    env.ledger().set_sequence_number(150);
    assert_eq!(s.amm.unlocked_shares(lp), locked);
    let (out_a, out_b) = s.amm.withdraw(lp, &locked);
    assert_eq!(out_a, 10_000);
    assert_eq!(out_b, 10_000);
    assert_eq!(s.amm.shares(lp), 0);
}
