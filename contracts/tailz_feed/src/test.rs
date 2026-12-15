#![cfg(test)]
extern crate std;

use super::*;
use mock_feed::{Asset as MockAsset, MockFeed, MockFeedClient};
use soroban_sdk::{
    Address, Env, symbol_short,
    testutils::{Address as _, Ledger},
    vec,
};

const H: u64 = 3_600;
const DAY: u64 = 86_400;
/// Monday 2026-12-14 00:00 UTC.
const MON: u64 = 1_797_206_400;
const WED_NOON: u64 = MON + 2 * DAY + 12 * H;
const FRI: u64 = MON + 4 * DAY;
const SAT: u64 = MON + 5 * DAY;
const SUN: u64 = MON + 6 * DAY;
const NEXT_MON: u64 = MON + 7 * DAY;
const NEXT_TUE: u64 = MON + 8 * DAY;

/// 1.00 with 14 decimals.
const ONE: i128 = 100_000_000_000_000;
/// The fund's official price: 1.06.
const OFFICIAL: i128 = 106 * ONE / 100;
/// Yesterday's official price: 1 bp lower, well within the yield.
const PREV: i128 = OFFICIAL - OFFICIAL / 10_000;
/// What it sells for: 1.059, from a 7-decimal source.
const SELLING_7: i128 = 10_590_000;
const SELLING: i128 = 105_900_000_000_000;

fn usdy_mock() -> MockAsset {
    MockAsset::Other(symbol_short!("USDY"))
}

fn usdy() -> Asset {
    Asset::Other(symbol_short!("USDY"))
}

fn config(official: &Address, selling: Option<&Address>) -> AssetConfig {
    AssetConfig {
        official: OfficialSource {
            feed: official.clone(),
            asset: usdy(),
            history: true,
        },
        selling: match selling {
            Some(feed) => Selling::Feed(SellingSource {
                feed: feed.clone(),
                asset: usdy(),
                max_age_secs: 900,
            }),
            None => Selling::Off,
        },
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
    tailz: TailzFeedClient<'a>,
    official: MockFeedClient<'a>,
    selling: MockFeedClient<'a>,
    admin: Address,
    fund: Asset,
}

fn setup(env: &Env) -> Setup<'_> {
    env.ledger().set_timestamp(WED_NOON);
    env.mock_all_auths();
    let admin = Address::generate(env);
    let official = MockFeedClient::new(env, &env.register(MockFeed, (&admin, 14u32)));
    let selling = MockFeedClient::new(env, &env.register(MockFeed, (&admin, 7u32)));
    let tailz = TailzFeedClient::new(env, &env.register(TailzFeed, (&admin,)));
    official.set_price(&usdy_mock(), &OFFICIAL, &PREV);
    selling.set_price(&usdy_mock(), &SELLING_7, &SELLING_7);
    // Key the fund by its token address, the way Blend asks for prices.
    let fund = Asset::Stellar(Address::generate(env));
    tailz.set_asset(&fund, &config(&official.address, Some(&selling.address)));
    Setup {
        tailz,
        official,
        selling,
        admin,
        fund,
    }
}

impl Setup<'_> {
    fn env(&self) -> &Env {
        &self.tailz.env
    }

    fn at(&self, ts: u64) {
        self.env().ledger().set_timestamp(ts);
    }

    fn update(&self, change: impl FnOnce(&mut AssetConfig)) {
        let mut c = self.tailz.config(&self.fund).unwrap();
        change(&mut c);
        self.tailz.set_asset(&self.fund, &c);
    }

    /// Passes: `lastprice` reports exactly the checked safe price, stamped now.
    fn passes(&self) -> Check {
        let check = self.tailz.check(&self.fund);
        let reported = self.tailz.lastprice(&self.fund).expect("lastprice should be Some");
        assert_eq!(reported.price, check.safe_price);
        assert_eq!(reported.timestamp, self.env().ledger().timestamp());
        assert!(check.safe_price > 0);
        check
    }

    /// Blocked: `check` names the rule and `lastprice` reports nothing.
    fn blocked(&self, err: TailzError) {
        assert_eq!(self.tailz.try_check(&self.fund).unwrap_err(), Ok(err));
        assert_eq!(self.tailz.lastprice(&self.fund), None);
    }

    fn official_frozen_at(&self, ts: u64) {
        self.official.set_frozen(&usdy_mock(), &Some(ts));
    }
}

// ----- SEP-40 surface -----

#[test]
fn reports_sep40_basics() {
    let env = Env::default();
    let s = setup(&env);
    assert_eq!(s.tailz.decimals(), 14);
    assert_eq!(s.tailz.base(), Asset::Other(symbol_short!("USD")));
    assert_eq!(s.tailz.resolution(), 86_400);
    assert_eq!(s.tailz.assets(), vec![&env, s.fund.clone()]);
    assert_eq!(s.tailz.admin(), s.admin);
    assert_eq!(s.tailz.price(&s.fund, &WED_NOON), None);
    assert_eq!(s.tailz.prices(&s.fund, &2), None);
}

// ----- happy path and decimals -----

#[test]
fn values_the_fund_at_the_lower_of_official_and_selling_price() {
    let env = Env::default();
    let s = setup(&env);
    let c = s.passes();
    assert_eq!(c.safe_price, SELLING);
    assert_eq!(c.official_price, OFFICIAL);
    assert_eq!(c.official_at, WED_NOON);
    assert_eq!(c.selling_price, Some(SELLING));
    assert_eq!(c.selling_at, Some(WED_NOON));
    assert_eq!(c.gap_bps, 9); // 0.094% below
    assert_eq!(c.change_bps, Some(1));
    assert!(c.market_open);
    assert_eq!(c.closed_discount_bps, 0);
    // Due Tuesday 22:00 (past its grace); next due Wednesday 22:00.
    assert_eq!(c.last_due, MON + DAY + 22 * H);
    assert_eq!(c.next_due, MON + 2 * DAY + 22 * H);
}

#[test]
fn converts_sources_with_different_decimals() {
    let env = Env::default();
    let s = setup(&env);
    let official6 = MockFeedClient::new(&env, &env.register(MockFeed, (&s.admin, 6u32)));
    let selling18 = MockFeedClient::new(&env, &env.register(MockFeed, (&s.admin, 18u32)));
    official6.set_price(&usdy_mock(), &1_060_000, &1_059_894);
    selling18.set_price(&usdy_mock(), &1_059_000_000_000_000_000, &1_059_000_000_000_000_000);
    s.tailz.set_asset(
        &s.fund,
        &config(&official6.address, Some(&selling18.address)),
    );
    let c = s.passes();
    assert_eq!(c.official_price, OFFICIAL);
    assert_eq!(c.safe_price, SELLING);
}

#[test]
fn works_with_only_an_official_source() {
    let env = Env::default();
    let s = setup(&env);
    s.tailz
        .set_asset(&s.fund, &config(&s.official.address, None));
    let c = s.passes();
    assert_eq!(c.safe_price, OFFICIAL);
    assert_eq!(c.selling_price, None);
    assert_eq!(c.gap_bps, 0);
}

#[test]
fn blocks_sources_with_too_many_decimals() {
    let env = Env::default();
    let s = setup(&env);
    let official20 = MockFeedClient::new(&env, &env.register(MockFeed, (&s.admin, 20u32)));
    official20.set_price(&usdy_mock(), &1, &1);
    s.tailz
        .set_asset(&s.fund, &config(&official20.address, None));
    s.blocked(TailzError::BadDecimals);
}

// ----- publishing schedule -----

#[test]
fn blocks_a_missed_publication() {
    let env = Env::default();
    let s = setup(&env);
    s.official_frozen_at(WED_NOON - 10 * DAY);
    s.blocked(TailzError::MissedPublish);
}

#[test]
fn accepts_yesterdays_on_time_publication() {
    let env = Env::default();
    let s = setup(&env);
    let tue_2210 = MON + DAY + 22 * H + 600;
    s.official_frozen_at(tue_2210);
    assert_eq!(s.passes().official_at, tue_2210);
}

#[test]
fn blocks_a_publication_one_day_late() {
    let env = Env::default();
    let s = setup(&env);
    s.official_frozen_at(MON + 22 * H);
    s.blocked(TailzError::MissedPublish);
}

#[test]
fn holds_fridays_price_over_the_weekend() {
    let env = Env::default();
    let s = setup(&env);
    s.official_frozen_at(FRI + 22 * H);

    s.at(SAT + 12 * H);
    let c = s.passes();
    assert!(!c.market_open);
    assert_eq!(c.closed_discount_bps, 25);
    s.at(SUN + 12 * H);
    s.passes();
    s.at(NEXT_MON + 12 * H);
    assert!(s.passes().market_open);
    // Monday's price isn't overdue until 22:00 + 4h grace.
    s.at(NEXT_MON + 23 * H);
    s.passes();
    s.at(NEXT_TUE + 3 * H);
    s.blocked(TailzError::MissedPublish);
}

#[test]
fn skips_bond_market_holidays() {
    let env = Env::default();
    let s = setup(&env);
    let holiday = calendar::day(NEXT_MON);
    s.tailz.set_holidays(&vec![&env, holiday]);
    assert_eq!(s.tailz.holidays(), vec![&env, holiday]);
    s.official_frozen_at(FRI + 22 * H);
    // Monday is a holiday: no Monday price is due, and the market is closed.
    s.at(NEXT_MON + 12 * H);
    assert!(!s.passes().market_open);
    s.at(NEXT_TUE + 3 * H);
    assert!(s.passes().market_open);
}

#[test]
fn rejects_timestamps_in_the_future() {
    let env = Env::default();
    let s = setup(&env);
    s.official_frozen_at(WED_NOON + 60);
    s.blocked(TailzError::BadTimestamp);

    let env = Env::default();
    let s = setup(&env);
    s.selling.set_frozen(&usdy_mock(), &Some(WED_NOON + 60));
    s.blocked(TailzError::BadTimestamp);
}

// ----- yield-based change cap -----

#[test]
fn accepts_a_move_within_the_yield() {
    let env = Env::default();
    let s = setup(&env);
    s.official
        .set_price(&usdy_mock(), &OFFICIAL, &105_500_000_000_000);
    assert_eq!(s.passes().change_bps, Some(47));
}

#[test]
fn blocks_a_jump_too_fast_for_the_fund() {
    let env = Env::default();
    let s = setup(&env);
    s.official
        .set_price(&usdy_mock(), &(OFFICIAL * 103 / 100), &OFFICIAL);
    s.blocked(TailzError::ImpossibleMove);
}

#[test]
fn blocks_a_drop_too_fast_for_the_fund() {
    let env = Env::default();
    let s = setup(&env);
    s.official
        .set_price(&usdy_mock(), &(OFFICIAL * 99 / 100), &OFFICIAL);
    s.blocked(TailzError::ImpossibleMove);
}

#[test]
fn skips_the_change_cap_without_history() {
    let env = Env::default();
    let s = setup(&env);
    s.official
        .set_price(&usdy_mock(), &(OFFICIAL * 103 / 100), &OFFICIAL);
    s.update(|c| c.official.history = false);
    let c = s.passes();
    assert_eq!(c.change_bps, None);
    assert_eq!(c.safe_price, SELLING);
}

// ----- official vs selling price -----

#[test]
fn values_a_thin_market_at_the_selling_price() {
    let env = Env::default();
    let s = setup(&env);
    s.selling.set_price(&usdy_mock(), &10_388_000, &10_388_000); // 2% below
    let c = s.passes();
    assert_eq!(c.gap_bps, 200);
    assert_eq!(c.safe_price, 103_880_000_000_000);
}

#[test]
fn blocks_a_selling_price_far_below_official() {
    let env = Env::default();
    let s = setup(&env);
    s.selling.set_price(&usdy_mock(), &9_752_000, &9_752_000); // 8% below
    s.blocked(TailzError::PriceGap);
}

#[test]
fn blocks_exactly_at_the_gap_threshold() {
    let env = Env::default();
    let s = setup(&env);
    s.selling.set_price(&usdy_mock(), &10_070_000, &10_070_000); // exactly 5% below
    s.blocked(TailzError::PriceGap);
}

#[test]
fn blocks_a_collapsed_selling_price() {
    let env = Env::default();
    let s = setup(&env);
    s.selling.set_price(&usdy_mock(), &0, &SELLING_7);
    s.blocked(TailzError::PriceGap);
}

#[test]
fn uses_the_official_price_when_selling_above_it() {
    let env = Env::default();
    let s = setup(&env);
    s.selling.set_price(&usdy_mock(), &10_700_000, &10_700_000); // 1.07
    let c = s.passes();
    assert_eq!(c.safe_price, OFFICIAL);
    assert_eq!(c.gap_bps, -94);
}

#[test]
fn blocks_a_stale_or_missing_selling_price() {
    let env = Env::default();
    let s = setup(&env);
    s.selling.set_frozen(&usdy_mock(), &Some(WED_NOON - 1_000));
    s.blocked(TailzError::SellingPriceStale);

    s.update(|c| {
        if let Selling::Feed(sell) = &mut c.selling {
            sell.asset = Asset::Other(symbol_short!("NOPE"));
        }
    });
    s.blocked(TailzError::SellingPriceStale);
}

// ----- market calendar -----

#[test]
fn discounts_instead_of_blocking_while_closed() {
    let env = Env::default();
    let s = setup(&env);
    s.update(|c| c.force_closed = true);
    let c = s.passes();
    assert!(!c.market_open);
    assert_eq!(c.closed_discount_bps, 25);
    assert_eq!(c.safe_price, SELLING * 9_975 / 10_000);
}

// ----- listing, missing prices, admin -----

#[test]
fn reports_nothing_for_unlisted_assets() {
    let env = Env::default();
    let s = setup(&env);
    let other = Asset::Stellar(Address::generate(&env));
    assert_eq!(
        s.tailz.try_check(&other).unwrap_err(),
        Ok(TailzError::NotListed)
    );
    assert_eq!(s.tailz.lastprice(&other), None);
}

#[test]
fn blocks_a_missing_or_zero_official_price() {
    let env = Env::default();
    let s = setup(&env);
    s.official.set_price(&usdy_mock(), &0, &PREV);
    s.blocked(TailzError::MissingPrice);

    s.update(|c| c.official.asset = Asset::Other(symbol_short!("NOPE")));
    s.blocked(TailzError::MissingPrice);
}

#[test]
fn lists_and_removes_assets() {
    let env = Env::default();
    let s = setup(&env);
    // Updating a listed asset doesn't list it twice.
    s.update(|c| c.block_gap_bps = 400);
    assert_eq!(s.tailz.assets().len(), 1);
    s.tailz.remove_asset(&s.fund);
    assert_eq!(s.tailz.assets().len(), 0);
    s.blocked(TailzError::NotListed);
    assert_eq!(
        s.tailz.try_remove_asset(&s.fund).unwrap_err(),
        Ok(TailzError::NotListed)
    );
}

#[test]
fn rejects_invalid_settings() {
    let env = Env::default();
    let s = setup(&env);
    let base = config(&s.official.address, Some(&s.selling.address));
    let cases: [fn(&mut AssetConfig); 5] = [
        |c| c.publish_hour_utc = 24,
        |c| c.block_gap_bps = 0,
        |c| c.closed_discount_bps = 10_000,
        |c| {
            if let Selling::Feed(sell) = &mut c.selling {
                sell.max_age_secs = 0;
            }
        },
        |c| c.grace_secs = 4 * DAY,
    ];
    for change in cases {
        let mut c = base.clone();
        change(&mut c);
        assert_eq!(
            s.tailz.try_set_asset(&s.fund, &c).unwrap_err(),
            Ok(TailzError::InvalidConfig)
        );
    }
    // Tailz can't use itself as a source.
    let mut c = base.clone();
    c.official.feed = s.tailz.address.clone();
    assert_eq!(
        s.tailz.try_set_asset(&s.fund, &c).unwrap_err(),
        Ok(TailzError::InvalidConfig)
    );
}

#[test]
fn only_the_admin_can_change_settings() {
    let env = Env::default();
    let s = setup(&env);
    let before = s.tailz.config(&s.fund);
    env.set_auths(&[]);
    let mut c = before.clone().unwrap();
    c.block_gap_bps = 10_000;
    assert!(s.tailz.try_set_asset(&s.fund, &c).is_err());
    assert!(s.tailz.try_remove_asset(&s.fund).is_err());
    assert!(s.tailz.try_set_holidays(&vec![&env, 1u32]).is_err());
    assert!(s.tailz.try_set_admin(&Address::generate(&env)).is_err());
    assert_eq!(s.tailz.config(&s.fund), before);
    assert_eq!(s.tailz.holidays().len(), 0);
}

// ----- calendar -----

#[test]
fn calendar_knows_the_days() {
    let env = Env::default();
    let none = Vec::<u32>::new(&env);
    assert_eq!(calendar::weekday(calendar::day(MON)), 1);
    assert_eq!(calendar::weekday(calendar::day(SAT)), 6);
    assert_eq!(calendar::weekday(calendar::day(SUN)), 0);
    assert!(!calendar::is_business_day(calendar::day(SAT), &none));
    // Friday 23:00: next due is Monday 22:00.
    assert_eq!(
        calendar::next_due(FRI + 23 * H, 22, &none),
        Some(NEXT_MON + 22 * H)
    );
    // Sunday noon: the last due publication is Friday 22:00.
    assert_eq!(
        calendar::last_due(SUN + 12 * H, 22, 4 * H, &none),
        Some(FRI + 22 * H)
    );
}
