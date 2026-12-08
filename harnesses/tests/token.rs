use havoc::Config;
use havoc_target_harnesses::TokenSystem;

#[test]
fn local_fixture_matches_its_invariants() {
    let stats = havoc::run::<TokenSystem>(Config {
        runs: 100,
        depth: 40,
        seed: Some(1),
        ..Config::default()
    });
    assert_eq!(stats.runs, 100);
    assert!(stats.steps > stats.rejected);
}

#[test]
fn transfer_to_muxed_address_reconciles_and_emits_muxed_id() {
    use havoc_target_token::{Token, TokenClient};
    use soroban_sdk::testutils::{Address as _, Events, MuxedAddress as _};
    use soroban_sdk::{Address, Env, IntoVal, Map, MuxedAddress, Symbol, Val};

    let env = Env::default();
    env.mock_all_auths();
    let admin = Address::generate(&env);
    let id = env.register(Token, (&admin,));
    let client = TokenClient::new(&env, &id);

    let alice = Address::generate(&env);
    let bob = Address::generate(&env);
    let muxed_id: u64 = 42_007;

    client.mint(&alice, &1_000);
    let muxed_bob = MuxedAddress::new(bob.clone(), muxed_id);
    client.transfer(&alice, &muxed_bob, &350);
    let events = env.events().all();

    assert_eq!(client.balance(&alice), 650);
    assert_eq!(client.balance(&bob), 350);
    assert_eq!(client.total_supply(), 1_000);
    let last = events
        .events()
        .last()
        .expect("transfer must publish an event");
    let data_debug = format!("{:?}", last.body);
    assert!(
        data_debug.contains("42007"),
        "expected muxed id 42007 in transfer event body, got: {data_debug}"
    );
    let _unused: (Map<Symbol, Val>, Val) = (Map::new(&env), muxed_id.into_val(&env));
}
