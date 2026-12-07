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
