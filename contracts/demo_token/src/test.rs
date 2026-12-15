#![cfg(test)]
extern crate std;

use super::*;
use soroban_sdk::{
    Env, Event, IntoVal, String,
    testutils::{Address as _, AuthorizedFunction, AuthorizedInvocation, Events, Ledger},
    vec,
};

const NOW: u64 = 1_797_379_200 + 12 * 3_600;
/// 1,000 tokens with 7 decimals.
const FAUCET: i128 = 1_000_0000000;

fn setup(env: &Env) -> (DemoTokenClient<'_>, Address) {
    env.ledger().set_timestamp(NOW);
    env.mock_all_auths();
    let admin = Address::generate(env);
    let id = env.register(
        DemoToken,
        (
            &admin,
            String::from_str(env, "Test USDY"),
            String::from_str(env, "tUSDY"),
            7u32,
            FAUCET,
        ),
    );
    (DemoTokenClient::new(env, &id), admin)
}

#[test]
fn has_token_metadata() {
    let env = Env::default();
    let (token, admin) = setup(&env);
    assert_eq!(token.name(), String::from_str(&env, "Test USDY"));
    assert_eq!(token.symbol(), String::from_str(&env, "tUSDY"));
    assert_eq!(token.decimals(), 7);
    assert_eq!(token.faucet_amount(), FAUCET);
    assert_eq!(token.admin(), admin);
}

#[test]
fn faucet_mints_the_fixed_amount() {
    let env = Env::default();
    let (token, _) = setup(&env);
    let judge = Address::generate(&env);
    assert_eq!(token.next_claim(&judge), 0);
    assert_eq!(token.faucet(&judge), FAUCET);
    // Only the claimer had to sign. (Auths only cover the latest call.)
    let auths = env.auths();
    assert_eq!(token.balance(&judge), FAUCET);
    assert_eq!(
        auths,
        std::vec![(
            judge.clone(),
            AuthorizedInvocation {
                function: AuthorizedFunction::Contract((
                    token.address.clone(),
                    soroban_sdk::Symbol::new(&env, "faucet"),
                    vec![&env, judge.into_val(&env)],
                )),
                sub_invocations: std::vec![],
            }
        )]
    );
}

#[test]
fn faucet_announces_the_claim() {
    let env = Env::default();
    let (token, _) = setup(&env);
    let judge = Address::generate(&env);
    token.faucet(&judge);
    let events = env.events().all().filter_by_contract(&token.address);
    let claimed = FaucetClaimed {
        to: judge,
        amount: FAUCET,
    }
    .to_xdr(&env, &token.address);
    assert!(events.events().contains(&claimed));
}

#[test]
fn faucet_allows_one_claim_per_day() {
    let env = Env::default();
    let (token, _) = setup(&env);
    let judge = Address::generate(&env);
    token.faucet(&judge);
    assert_eq!(token.next_claim(&judge), NOW + 86_400);

    env.ledger().set_timestamp(NOW + 86_399);
    assert_eq!(
        token.try_faucet(&judge).unwrap_err(),
        Ok(Error::ClaimedRecently.into())
    );
    assert_eq!(token.balance(&judge), FAUCET);

    // Others aren't affected.
    let other = Address::generate(&env);
    token.faucet(&other);

    env.ledger().set_timestamp(NOW + 86_400);
    token.faucet(&judge);
    assert_eq!(token.balance(&judge), 2 * FAUCET);
}

#[test]
fn faucet_needs_the_claimers_signature() {
    let env = Env::default();
    let (token, _) = setup(&env);
    env.set_auths(&[]);
    assert!(token.try_faucet(&Address::generate(&env)).is_err());
}

#[test]
fn faucet_can_be_turned_off() {
    let env = Env::default();
    let (token, _) = setup(&env);
    token.set_faucet_amount(&0);
    assert_eq!(
        token.try_faucet(&Address::generate(&env)).unwrap_err(),
        Ok(Error::FaucetClosed.into())
    );
}

#[test]
fn only_the_admin_mints() {
    let env = Env::default();
    let (token, _) = setup(&env);
    let pool = Address::generate(&env);
    token.mint(&pool, &5);
    assert_eq!(token.balance(&pool), 5);
    assert_eq!(
        token.try_mint(&pool, &0).unwrap_err(),
        Ok(Error::InvalidAmount.into())
    );

    env.set_auths(&[]);
    assert!(token.try_mint(&pool, &5).is_err());
    assert!(token.try_set_faucet_amount(&1).is_err());
    assert!(token.try_set_admin(&pool).is_err());
    assert_eq!(token.balance(&pool), 5);
}

#[test]
fn transfers_like_a_standard_token() {
    let env = Env::default();
    let (token, _) = setup(&env);
    let a = Address::generate(&env);
    let b = Address::generate(&env);
    token.faucet(&a);
    token.transfer(&a, &b, &250);
    assert_eq!(token.balance(&a), FAUCET - 250);
    assert_eq!(token.balance(&b), 250);
}
