use havoc::Config;
use havoc_target_harnesses::{AmmSystem, TokenSystem};

fn main() {
    let config = Config {
        runs: 100,
        seed: Some(1),
        ..Config::default()
    };
    let token = havoc::run::<TokenSystem>(config.clone());
    let pool = havoc::run::<AmmSystem>(config);
    println!("Token: {} checked steps", token.steps);
    println!("Pool: {} checked steps", pool.steps);
}
