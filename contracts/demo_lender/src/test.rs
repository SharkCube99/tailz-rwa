#![cfg(test)]
extern crate std;

use super::*;
use demo_token::{DemoToken, DemoTokenClient};
use mock_feed::{Asset as MockAsset, MockFeed, MockFeedClient};
use soroban_sdk::{
    Env, Event, IntoVal, String, symbol_short,
    testutils::{Address as _, AuthorizedFunction, Events, Ledger},
};
use tailz_feed::{
    Asset as TailzAsset, AssetConfig, OfficialSource, Selling, SellingSource, TailzError,
    TailzFeed, TailzFeedClient,
};

const H: u64 = 3_600;
const DAY: u64 = 86_400;
/// Wednesday 2026-12-16 12:00 UTC.
const NOW: u64 = 1_797_379_200 + 12 * H;

/// 1.00 with 14 decimals (Tailz).
const ONE: i128 = 100_000_000_000_000;
const OFFICIAL: i128 = 106 * ONE / 100;
const PREV: i128 = OFFICIAL - OFFICIAL / 10_000;
/// Selling price 1.059 from a 7-decimal source.
const SELLING_7: i128 = 10_590_000;
const SAFE: i128 = 105_900_000_000_000;

/// Token amounts with 7 decimals.
const UNIT: i128 = 10_000_000;
const FAUCET: i128 = 1_000 * UNIT;
const RESERVE: i128 = 1_000_000 * UNIT;
/// 1,000 Test USDY x 1.059 x 80% = 847.2 USDC.
const LIMIT_1000: i128 = 8_472_000_000;

fn usdy_key() -> MockAsset {
    MockAsset::Other(symbol_short!("USDY"))
}

fn normal() -> Symbol {
    symbol_short!("normal")
}

fn usdy() -> Symbol {
    symbol_short!("USDY")
}

fn token<'a>(env: &Env, admin: &Address, symbol: &str, decimals: u32, faucet: i128) -> DemoTokenClient<'a> {
    let id = env.register(
        DemoToken,
        (
            admin,
            String::from_str(env, symbol),
            String::from_str(env, symbol),
            decimals,
            faucet,
        ),
    );
    DemoTokenClient::new(env, &id)
}

fn tailz_config(env: &Env, official: &Address, selling: &Address, selling_key: &str) -> AssetConfig {
    AssetConfig {
        official: OfficialSource {
            feed: official.clone(),
            asset: TailzAsset::Other(symbol_short!("USDY")),
            history: true,
        },
        selling: Selling::Feed(SellingSource {
            feed: selling.clone(),
            asset: TailzAsset::Other(Symbol::new(env, selling_key)),
            max_age_secs: 900,
        }),
        publish_hour_utc: 22,
        grace_secs: 4 * H,
        max_apy_bps: 600,
        move_tolerance_bps: 50,
        block_gap_bps: 500,
        closed_discount_bps: 25,
        force_closed: false,
    }
}

struct Setup<'a> {
    env: Env,
    lender: DemoLenderClient<'a>,
    tailz: TailzFeedClient<'a>,
    official: MockFeedClient<'a>,
    selling: MockFeedClient<'a>,
    fund_token: DemoTokenClient<'a>,
    usdc: DemoTokenClient<'a>,
    admin: Address,
    user: Address,
}

fn setup<'a>(usdc_decimals: u32) -> Setup<'a> {
    let env = Env::default();
    env.ledger().set_timestamp(NOW);
    env.mock_all_auths();
    let admin = Address::generate(&env);

    let official = MockFeedClient::new(&env, &env.register(MockFeed, (&admin, 14u32)));
    let selling = MockFeedClient::new(&env, &env.register(MockFeed, (&admin, 7u32)));
    official.set_price(&usdy_key(), &OFFICIAL, &PREV);
    selling.set_price(&usdy_key(), &SELLING_7, &SELLING_7);

    let fund_token = token(&env, &admin, "tUSDY", 7, FAUCET);
    let usdc = token(&env, &admin, "tUSDC", usdc_decimals, 0);

    // List the fund on Tailz by its token address, the way Blend asks.
    let tailz = TailzFeedClient::new(&env, &env.register(TailzFeed, (&admin,)));
    tailz.set_asset(
        &TailzAsset::Stellar(fund_token.address.clone()),
        &tailz_config(&env, &official.address, &selling.address, "USDY"),
    );

    let lender = DemoLenderClient::new(
        &env,
        &env.register(DemoLender, (&admin, &usdc.address, 8_000u32)),
    );
    lender.set_scenario(&normal(), &tailz.address);
    lender.set_fund(
        &usdy(),
        &FundInfo {
            token: fund_token.address.clone(),
            oracle_asset: Asset::Stellar(fund_token.address.clone()),
        },
    );
    usdc.mint(&lender.address, &(RESERVE / 10i128.pow(7 - usdc_decimals.min(7))));

    let user = Address::generate(&env);
    fund_token.faucet(&user);

    Setup {
        env,
        lender,
        tailz,
        official,
        selling,
        fund_token,
        usdc,
        admin,
        user,
    }
}

impl Setup<'_> {
    fn borrow(&self, collateral: i128, usdc: i128) -> BorrowResult {
        self.lender
            .borrow(&self.user, &normal(), &usdy(), &collateral, &usdc)
    }

    fn lender_events(&self) -> std::vec::Vec<soroban_sdk::xdr::ContractEvent> {
        self.env
            .events()
            .all()
            .filter_by_contract(&self.lender.address)
            .events()
            .to_vec()
    }

    fn balances(&self) -> [i128; 4] {
        [
            self.fund_token.balance(&self.user),
            self.fund_token.balance(&self.lender.address),
            self.usdc.balance(&self.user),
            self.usdc.balance(&self.lender.address),
        ]
    }

    /// Blocked: the call succeeds, returns the reason, records it, and moves nothing.
    fn assert_blocked(&self, collateral: i128, usdc: i128, reason_code: u32) {
        let before = self.balances();
        assert_eq!(self.borrow(collateral, usdc), BorrowResult::Blocked(reason_code));
        // Events only cover the latest call, so read them before the balances.
        assert_eq!(
            self.lender_events(),
            std::vec![
                BorrowBlocked {
                    user: self.user.clone(),
                    fund: usdy(),
                    scenario: normal(),
                    reason_code,
                }
                .to_xdr(&self.env, &self.lender.address)
            ]
        );
        assert_eq!(self.balances(), before);
    }
}

// ----- happy path -----

#[test]
fn quotes_the_limit_from_the_tailz_price() {
    let s = setup(7);
    assert_eq!(
        s.lender.borrow_limit(&normal(), &usdy(), &FAUCET),
        Limit {
            safe_price: Some(SAFE),
            reason_code: 0,
            max_usdc: LIMIT_1000,
            reserve_usdc: RESERVE,
        }
    );
}

#[test]
fn converts_between_token_decimals() {
    // USDC with 6 decimals, like real USDC on many chains.
    let s = setup(6);
    let limit = s.lender.borrow_limit(&normal(), &usdy(), &FAUCET);
    assert_eq!(limit.max_usdc, 847_200_000);
    assert_eq!(limit.reserve_usdc, RESERVE / 10);
}

#[test]
fn borrows_and_moves_exact_amounts() {
    let s = setup(7);
    let usdc_amount = 800 * UNIT;
    assert_eq!(s.borrow(FAUCET, usdc_amount), BorrowResult::Borrowed(SAFE));
    // Events only cover the latest call, so read them before the balances.
    let events = s.lender_events();
    assert_eq!(
        s.balances(),
        [0, FAUCET, usdc_amount, RESERVE - usdc_amount]
    );
    assert_eq!(
        events,
        std::vec![
            Borrowed {
                user: s.user.clone(),
                fund: usdy(),
                scenario: normal(),
                collateral_amount: FAUCET,
                usdc_amount,
                safe_price: SAFE,
            }
            .to_xdr(&s.env, &s.lender.address)
        ]
    );
}

#[test]
fn borrows_exactly_at_the_limit() {
    let s = setup(7);
    assert_eq!(s.borrow(FAUCET, LIMIT_1000), BorrowResult::Borrowed(SAFE));
}

#[test]
fn borrowing_needs_the_users_signature() {
    let s = setup(7);
    s.borrow(FAUCET, 800 * UNIT);
    let auths = s.env.auths();
    assert_eq!(auths.len(), 1);
    let (who, invocation) = &auths[0];
    assert_eq!(who, &s.user);
    assert_eq!(
        invocation.function,
        AuthorizedFunction::Contract((
            s.lender.address.clone(),
            soroban_sdk::Symbol::new(&s.env, "borrow"),
            (
                s.user.clone(),
                normal(),
                usdy(),
                FAUCET,
                800 * UNIT
            )
                .into_val(&s.env),
        ))
    );

    s.env.set_auths(&[]);
    let before = s.balances();
    assert!(
        s.lender
            .try_borrow(&s.user, &normal(), &usdy(), &FAUCET, &(800 * UNIT))
            .is_err()
    );
    assert_eq!(s.balances(), before);
}

// ----- blocks -----

#[test]
fn blocks_a_borrow_over_the_limit() {
    let s = setup(7);
    s.assert_blocked(FAUCET, LIMIT_1000 + 1, OVER_LIMIT);
}

#[test]
fn records_every_tailz_block_reason_and_moves_nothing() {
    let cases: [(fn(&Setup), TailzError); 6] = [
        (
            |s| {
                s.official
                    .set_frozen(&usdy_key(), &Some(NOW - 10 * DAY))
            },
            TailzError::MissedPublish,
        ),
        (
            |s| s.selling.set_price(&usdy_key(), &9_752_000, &9_752_000),
            TailzError::PriceGap,
        ),
        (
            |s| {
                s.official
                    .set_price(&usdy_key(), &(OFFICIAL * 103 / 100), &OFFICIAL)
            },
            TailzError::ImpossibleMove,
        ),
        (
            |s| s.selling.set_frozen(&usdy_key(), &Some(NOW - 1_000)),
            TailzError::SellingPriceStale,
        ),
        (
            |s| s.official.set_price(&usdy_key(), &0, &PREV),
            TailzError::MissingPrice,
        ),
        (
            |s| {
                s.tailz
                    .remove_asset(&TailzAsset::Stellar(s.fund_token.address.clone()))
            },
            TailzError::NotListed,
        ),
    ];
    for (break_it, reason) in cases {
        let s = setup(7);
        break_it(&s);
        let code = reason as u32;
        assert_eq!(
            s.lender.borrow_limit(&normal(), &usdy(), &FAUCET),
            Limit {
                safe_price: None,
                reason_code: code,
                max_usdc: 0,
                reserve_usdc: RESERVE,
            }
        );
        // Even a tiny borrow is blocked.
        s.assert_blocked(FAUCET, 1, code);
    }
}

#[test]
fn closed_market_discount_lowers_the_limit() {
    let s = setup(7);
    let fund = TailzAsset::Stellar(s.fund_token.address.clone());
    let mut config = s.tailz.config(&fund).unwrap();
    config.force_closed = true;
    s.tailz.set_asset(&fund, &config);
    let limit = s.lender.borrow_limit(&normal(), &usdy(), &FAUCET);
    assert_eq!(limit.safe_price, Some(SAFE * 9_975 / 10_000));
    assert_eq!(limit.max_usdc, 8_450_820_000);
    assert_eq!(limit.reason_code, 0);
}

#[test]
fn each_scenario_reads_its_own_feed() {
    let s = setup(7);
    // A second Tailz instance whose selling price is 8% below official.
    s.selling
        .set_price(&MockAsset::Other(symbol_short!("USDY_CR")), &9_752_000, &9_752_000);
    let crash = TailzFeedClient::new(&s.env, &s.env.register(TailzFeed, (&s.admin,)));
    crash.set_asset(
        &TailzAsset::Stellar(s.fund_token.address.clone()),
        &tailz_config(&s.env, &s.official.address, &s.selling.address, "USDY_CR"),
    );
    let crash_name = symbol_short!("crash");
    s.lender.set_scenario(&crash_name, &crash.address);

    assert_eq!(
        s.lender
            .borrow(&s.user, &crash_name, &usdy(), &FAUCET, &UNIT),
        BorrowResult::Blocked(TailzError::PriceGap as u32)
    );
    assert_eq!(s.borrow(FAUCET, UNIT), BorrowResult::Borrowed(SAFE));
}

// ----- errors and config -----

#[test]
fn rejects_unknown_names_and_bad_amounts() {
    let s = setup(7);
    let nope = symbol_short!("nope");
    assert_eq!(
        s.lender.try_borrow_limit(&nope, &usdy(), &FAUCET).unwrap_err(),
        Ok(Error::UnknownScenario.into())
    );
    assert_eq!(
        s.lender.try_borrow_limit(&normal(), &nope, &FAUCET).unwrap_err(),
        Ok(Error::UnknownFund.into())
    );
    assert_eq!(
        s.lender
            .try_borrow(&s.user, &normal(), &usdy(), &0, &UNIT)
            .unwrap_err(),
        Ok(Error::InvalidAmount.into())
    );
    assert_eq!(
        s.lender
            .try_borrow(&s.user, &normal(), &usdy(), &FAUCET, &-1)
            .unwrap_err(),
        Ok(Error::InvalidAmount.into())
    );
}

#[test]
fn fails_when_the_reserve_is_too_low() {
    let s = setup(7);
    // A second pool holding only 10 USDC.
    let empty = DemoLenderClient::new(
        &s.env,
        &s.env
            .register(DemoLender, (&s.admin, &s.usdc.address, 8_000u32)),
    );
    empty.set_scenario(&normal(), &s.tailz.address);
    empty.set_fund(
        &usdy(),
        &FundInfo {
            token: s.fund_token.address.clone(),
            oracle_asset: Asset::Stellar(s.fund_token.address.clone()),
        },
    );
    s.usdc.mint(&empty.address, &(10 * UNIT));
    assert_eq!(
        empty
            .try_borrow(&s.user, &normal(), &usdy(), &FAUCET, &(11 * UNIT))
            .unwrap_err(),
        Ok(Error::ReserveTooLow.into())
    );
    assert_eq!(s.fund_token.balance(&s.user), FAUCET);
}

#[test]
fn rejects_invalid_settings() {
    let s = setup(7);
    for ltv in [0u32, 10_000] {
        assert_eq!(
            s.lender.try_set_max_ltv(&ltv).unwrap_err(),
            Ok(Error::InvalidConfig.into())
        );
    }
    let usdc_as_fund = FundInfo {
        token: s.usdc.address.clone(),
        oracle_asset: Asset::Stellar(s.usdc.address.clone()),
    };
    assert_eq!(
        s.lender.try_set_fund(&usdy(), &usdc_as_fund).unwrap_err(),
        Ok(Error::InvalidConfig.into())
    );
    assert_eq!(
        s.lender
            .try_set_scenario(&normal(), &s.lender.address)
            .unwrap_err(),
        Ok(Error::InvalidConfig.into())
    );

    s.lender.set_max_ltv(&5_000);
    assert_eq!(
        s.lender.borrow_limit(&normal(), &usdy(), &FAUCET).max_usdc,
        5_295_000_000
    );
    s.lender.remove_scenario(&normal());
    assert_eq!(s.lender.scenarios().len(), 0);
    s.lender.remove_fund(&usdy());
    assert_eq!(s.lender.funds().len(), 0);
}

#[test]
fn only_the_admin_changes_settings() {
    let s = setup(7);
    s.env.set_auths(&[]);
    let other = Address::generate(&s.env);
    assert!(s.lender.try_set_scenario(&normal(), &other).is_err());
    assert!(s.lender.try_remove_scenario(&normal()).is_err());
    assert!(s.lender.try_remove_fund(&usdy()).is_err());
    assert!(s.lender.try_set_max_ltv(&5_000).is_err());
    assert!(s.lender.try_set_admin(&other).is_err());
    assert_eq!(s.lender.scenarios().get(normal()), Some(s.tailz.address.clone()));
    assert_eq!(s.lender.max_ltv_bps(), 8_000);
    assert_eq!(s.lender.admin(), s.admin);
}
