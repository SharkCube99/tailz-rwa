#![cfg(test)]
extern crate std;

use super::*;
use soroban_sdk::{
    Address, Env, symbol_short,
    testutils::{Address as _, Ledger},
};

/// Wednesday 2026-12-16 12:00 UTC.
const NOW: u64 = 1_797_379_200 + 12 * 3600;

fn setup(env: &Env) -> (Address, MockFeedClient<'_>) {
    env.ledger().set_timestamp(NOW);
    let admin = Address::generate(env);
    let id = env.register(MockFeed, (&admin, 14u32));
    (admin, MockFeedClient::new(env, &id))
}

fn usdy() -> Asset {
    Asset::Other(symbol_short!("USDY"))
}

#[test]
fn reports_sep40_basics() {
    let env = Env::default();
    let (admin, feed) = setup(&env);
    assert_eq!(feed.decimals(), 14);
    assert_eq!(feed.base(), Asset::Other(symbol_short!("USD")));
    assert_eq!(feed.resolution(), 300);
    assert_eq!(feed.admin(), admin);
    assert_eq!(feed.assets().len(), 0);
}

#[test]
fn unknown_asset_has_no_price() {
    let env = Env::default();
    let (_, feed) = setup(&env);
    assert_eq!(feed.lastprice(&usdy()), None);
    assert_eq!(feed.prices(&usdy(), &2), None);
    env.mock_all_auths();
    assert_eq!(
        feed.try_set_frozen(&usdy(), &Some(NOW)).unwrap_err(),
        Ok(Error::UnknownAsset)
    );
}

#[test]
fn live_mode_is_always_fresh() {
    let env = Env::default();
    let (_, feed) = setup(&env);
    env.mock_all_auths();
    feed.set_price(&usdy(), &106, &105);
    assert_eq!(
        feed.lastprice(&usdy()),
        Some(PriceData {
            price: 106,
            timestamp: NOW
        })
    );
    // An hour later the same price carries the new time.
    env.ledger().set_timestamp(NOW + 3600);
    assert_eq!(feed.lastprice(&usdy()).unwrap().timestamp, NOW + 3600);
    // The asset is listed once, even after a second update.
    feed.set_price(&usdy(), &107, &106);
    assert_eq!(feed.assets().len(), 1);
}

#[test]
fn frozen_mode_keeps_its_time_until_unfrozen() {
    let env = Env::default();
    let (_, feed) = setup(&env);
    env.mock_all_auths();
    feed.set_price(&usdy(), &106, &105);
    feed.set_frozen(&usdy(), &Some(NOW - 600));
    env.ledger().set_timestamp(NOW + 3600);
    assert_eq!(feed.lastprice(&usdy()).unwrap().timestamp, NOW - 600);
    // Updating the price keeps the asset frozen.
    feed.set_price(&usdy(), &108, &106);
    assert_eq!(
        feed.lastprice(&usdy()),
        Some(PriceData {
            price: 108,
            timestamp: NOW - 600
        })
    );
    feed.set_frozen(&usdy(), &None);
    assert_eq!(feed.lastprice(&usdy()).unwrap().timestamp, NOW + 3600);
}

#[test]
fn history_returns_newest_first_one_day_apart() {
    let env = Env::default();
    let (_, feed) = setup(&env);
    env.mock_all_auths();
    feed.set_price(&usdy(), &106, &105);
    let records = feed.prices(&usdy(), &2).unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(
        records.get(0).unwrap(),
        PriceData {
            price: 106,
            timestamp: NOW
        }
    );
    assert_eq!(
        records.get(1).unwrap(),
        PriceData {
            price: 105,
            timestamp: NOW - 86_400
        }
    );
    assert_eq!(feed.prices(&usdy(), &1).unwrap().len(), 1);
    assert_eq!(feed.prices(&usdy(), &0), None);
    assert_eq!(feed.price(&usdy(), &(NOW - 86_400)).unwrap().price, 105);
    assert_eq!(feed.price(&usdy(), &(NOW - 1)), None);
}

#[test]
fn rejects_negative_prices() {
    let env = Env::default();
    let (_, feed) = setup(&env);
    env.mock_all_auths();
    assert_eq!(
        feed.try_set_price(&usdy(), &-1, &1).unwrap_err(),
        Ok(Error::InvalidPrice)
    );
    // Zero is allowed so Tailz's tests can simulate a collapsed price.
    feed.set_price(&usdy(), &0, &1);
}

#[test]
fn only_admin_can_change_prices() {
    let env = Env::default();
    let (_, feed) = setup(&env);
    // No authorization is mocked, so the admin check fails.
    assert!(feed.try_set_price(&usdy(), &106, &105).is_err());
    assert!(feed.try_set_admin(&Address::generate(&env)).is_err());
    assert_eq!(feed.lastprice(&usdy()), None);
}
