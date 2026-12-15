#![no_std]
//! Tailz: a SEP-40 price feed for tokenized funds.
//!
//! Tailz reads a fund's official price (and optionally what the token sells
//! for) from other SEP-40 feeds, and only reports a price when it is safe to
//! lend against. A lending pool such as Blend plugs it in by address.
//!
//! The rules, in order (see CLAUDE.md for the reasoning):
//! 1. The asset must be listed.
//! 2. The official source must return a positive price.
//! 3. Every source is converted to 14 decimals.
//! 4. The official price must be on schedule for the business-day calendar.
//! 5. The official price can't move faster than the fund's yield allows.
//! 6. The selling price must be fresh. The fund is valued at the lower of the
//!    two prices, and blocked if the selling price is too far below.
//! 7. While the bond market is closed, a small discount is applied (no block).
//!
//! `lastprice` returns `None` exactly when `check` returns an error.
//! Its timestamp is the time Tailz verified the price, not the fund's publish
//! time. Blend rejects prices older than 24 hours, which would freeze every
//! pool over a weekend; Tailz's own schedule check does the freshness work.
//! `check` exposes the real publish time.

use soroban_sdk::{
    Address, BytesN, ContractExecutable, Env, Symbol, Vec, contract, contractclient,
    contracterror, contractimpl, contracttype, symbol_short,
};

mod calendar;

/// Tailz reports every price with 14 decimals (Reflector's convention).
pub const DECIMALS: u32 = 14;
/// Sources reporting more decimals than this are treated as misconfigured.
const MAX_SOURCE_DECIMALS: u32 = 18;
const BPS: i128 = 10_000;
const YEAR_SECS: i128 = 31_536_000;
const DAY_LEDGERS: u32 = 17_280;
/// Keep the contract alive for 60 days after each use, so the demo survives judging.
const TTL_EXTEND_TO: u32 = 60 * DAY_LEDGERS;
const TTL_THRESHOLD: u32 = TTL_EXTEND_TO - DAY_LEDGERS;

// ----- SEP-40 types: variant and field names are part of the standard's XDR shape -----

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Asset {
    Stellar(Address),
    Other(Symbol),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

/// The read side of SEP-40 that Tailz calls on its sources.
#[contractclient(name = "Sep40Client")]
pub trait Sep40 {
    fn decimals(env: Env) -> u32;
    fn lastprice(env: Env, asset: Asset) -> Option<PriceData>;
    fn prices(env: Env, asset: Asset, records: u32) -> Option<Vec<PriceData>>;
}

// ----- configuration -----

/// Where a fund's official price comes from (RedStone on mainnet).
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OfficialSource {
    pub feed: Address,
    pub asset: Asset,
    /// The source supports `prices(asset, 2)`, which enables the change cap.
    pub history: bool,
}

/// Where the price the token actually sells for comes from.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SellingSource {
    pub feed: Address,
    pub asset: Asset,
    pub max_age_secs: u64,
}

/// Whether a selling-price source is configured.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Selling {
    Off,
    Feed(SellingSource),
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssetConfig {
    pub official: OfficialSource,
    pub selling: Selling,
    /// Hour (UTC) the official price is due on each business day.
    pub publish_hour_utc: u32,
    /// How late (or early) the official price may be.
    pub grace_secs: u64,
    /// The fund's highest plausible yield; caps how fast its price may rise.
    pub max_apy_bps: u32,
    /// Extra room for rounding and fees, up or down.
    pub move_tolerance_bps: u32,
    /// Block when the selling price is this far below the official price.
    pub block_gap_bps: u32,
    /// Discount applied while the bond market is closed.
    pub closed_discount_bps: u32,
    /// Demo override: treat the market as closed.
    pub force_closed: bool,
}

/// Everything Tailz checked, for apps and the dashboard.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Check {
    /// The price Tailz reports (14 decimals).
    pub safe_price: i128,
    pub official_price: i128,
    /// When the fund published its official price.
    pub official_at: u64,
    pub selling_price: Option<i128>,
    pub selling_at: Option<u64>,
    /// How far the selling price is below the official price (negative = above).
    pub gap_bps: i128,
    /// The official price's move since its previous record, when known.
    pub change_bps: Option<i128>,
    /// Discount applied because the market is closed (0 when open).
    pub closed_discount_bps: u32,
    pub market_open: bool,
    /// The publication the official price had to be at least as recent as.
    pub last_due: u64,
    /// The next scheduled publication (0 if none found).
    pub next_due: u64,
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum TailzError {
    /// The asset isn't listed.
    NotListed = 1,
    /// The official source has no usable price.
    MissingPrice = 2,
    /// A source reports too many decimals, or a price out of range.
    BadDecimals = 3,
    /// The official price wasn't published on schedule.
    MissedPublish = 4,
    /// A source reports a time in the future.
    BadTimestamp = 5,
    /// The official price moved faster than the fund's yield allows.
    ImpossibleMove = 6,
    /// The selling price is missing or too old.
    SellingPriceStale = 7,
    /// The selling price is too far below the official price.
    PriceGap = 8,
    /// The asset's settings are out of range.
    InvalidConfig = 9,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Assets,
    Holidays,
    Config(Asset),
}

#[contract]
pub struct TailzFeed;

#[contractimpl]
impl TailzFeed {
    pub fn __constructor(env: Env, admin: Address) {
        let storage = env.storage().instance();
        storage.set(&DataKey::Admin, &admin);
        storage.set(&DataKey::Assets, &Vec::<Asset>::new(&env));
        storage.set(&DataKey::Holidays, &Vec::<u32>::new(&env));
        bump(&env);
    }

    // ----- SEP-40 read interface (what Blend calls) -----

    /// Prices are quoted in USD.
    pub fn base(env: Env) -> Asset {
        bump(&env);
        Asset::Other(symbol_short!("USD"))
    }

    pub fn assets(env: Env) -> Vec<Asset> {
        bump(&env);
        assets(&env)
    }

    pub fn decimals(env: Env) -> u32 {
        bump(&env);
        DECIMALS
    }

    /// Official fund prices are published daily.
    pub fn resolution(env: Env) -> u32 {
        bump(&env);
        86_400
    }

    /// The safe price, or `None` when any rule blocks it.
    /// The timestamp is when Tailz verified the price (see the crate docs).
    pub fn lastprice(env: Env, asset: Asset) -> Option<PriceData> {
        let now = env.ledger().timestamp();
        Self::check(env, asset).ok().map(|c| PriceData {
            price: c.safe_price,
            timestamp: now,
        })
    }

    /// Tailz is a live check, not a price history.
    pub fn price(env: Env, asset: Asset, timestamp: u64) -> Option<PriceData> {
        let _ = (asset, timestamp);
        bump(&env);
        None
    }

    /// Tailz is a live check, not a price history.
    pub fn prices(env: Env, asset: Asset, records: u32) -> Option<Vec<PriceData>> {
        let _ = (asset, records);
        bump(&env);
        None
    }

    // ----- detailed view -----

    /// Run every rule and return what was checked, or the first rule that blocks.
    pub fn check(env: Env, asset: Asset) -> Result<Check, TailzError> {
        bump(&env);
        let config: AssetConfig = env
            .storage()
            .instance()
            .get(&DataKey::Config(asset))
            .ok_or(TailzError::NotListed)?;
        evaluate(&env, &config)
    }

    pub fn config(env: Env, asset: Asset) -> Option<AssetConfig> {
        bump(&env);
        env.storage().instance().get(&DataKey::Config(asset))
    }

    pub fn holidays(env: Env) -> Vec<u32> {
        bump(&env);
        holidays(&env)
    }

    // ----- admin -----

    /// List an asset, or replace its settings.
    pub fn set_asset(env: Env, asset: Asset, config: AssetConfig) -> Result<(), TailzError> {
        require_admin(&env);
        validate(&env, &config)?;
        let storage = env.storage().instance();
        let key = DataKey::Config(asset.clone());
        if !storage.has(&key) {
            let mut list = assets(&env);
            list.push_back(asset);
            storage.set(&DataKey::Assets, &list);
        }
        storage.set(&key, &config);
        bump(&env);
        Ok(())
    }

    pub fn remove_asset(env: Env, asset: Asset) -> Result<(), TailzError> {
        require_admin(&env);
        let storage = env.storage().instance();
        let key = DataKey::Config(asset.clone());
        if !storage.has(&key) {
            return Err(TailzError::NotListed);
        }
        storage.remove(&key);
        let mut list = assets(&env);
        if let Some(i) = list.first_index_of(&asset) {
            list.remove(i);
        }
        storage.set(&DataKey::Assets, &list);
        bump(&env);
        Ok(())
    }

    /// Bond-market holidays as UTC day numbers (`timestamp / 86400`).
    pub fn set_holidays(env: Env, days: Vec<u32>) {
        require_admin(&env);
        env.storage().instance().set(&DataKey::Holidays, &days);
        bump(&env);
    }

    pub fn admin(env: Env) -> Address {
        bump(&env);
        env.storage().instance().get(&DataKey::Admin).unwrap()
    }

    pub fn set_admin(env: Env, new_admin: Address) {
        require_admin(&env);
        env.storage().instance().set(&DataKey::Admin, &new_admin);
        bump(&env);
    }

    /// Replace this contract's code, keeping its address and settings.
    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) {
        require_admin(&env);
        env.deployer()
            .update_current_contract(ContractExecutable::Wasm(new_wasm_hash));
    }
}

fn evaluate(env: &Env, config: &AssetConfig) -> Result<Check, TailzError> {
    let now = env.ledger().timestamp();
    let holidays = holidays(env);

    // Rules 2-3: the official price, converted to 14 decimals.
    let official_feed = Sep40Client::new(env, &config.official.feed);
    let official_decimals = source_decimals(&official_feed).ok_or(TailzError::MissingPrice)?;
    let official_raw = match official_feed.try_lastprice(&config.official.asset) {
        Ok(Ok(Some(p))) => p,
        _ => return Err(TailzError::MissingPrice),
    };
    if official_raw.price <= 0 {
        return Err(TailzError::MissingPrice);
    }
    if official_raw.timestamp > now {
        return Err(TailzError::BadTimestamp);
    }
    let official = to_decimals(official_raw.price, official_decimals)?;
    let official_at = official_raw.timestamp;

    // Rule 4: on schedule for the business-day calendar.
    let last_due = calendar::last_due(now, config.publish_hour_utc, config.grace_secs, &holidays)
        .ok_or(TailzError::InvalidConfig)?;
    let next_due = calendar::next_due(now, config.publish_hour_utc, &holidays).unwrap_or(0);
    if official_at.saturating_add(config.grace_secs) < last_due {
        return Err(TailzError::MissedPublish);
    }

    // Rule 5: no faster than the fund's yield allows.
    let mut change_bps = None;
    if config.official.history {
        if let Some(prev) = previous_record(&official_feed, &config.official.asset, official_at) {
            if prev.price > 0 {
                let prev_price = to_decimals(prev.price, official_decimals)?;
                let change = mul_div(official - prev_price, BPS, prev_price)?;
                let elapsed = (official_at - prev.timestamp) as i128;
                let tolerance = config.move_tolerance_bps as i128;
                let max_rise = (config.max_apy_bps as i128) * elapsed / YEAR_SECS + tolerance;
                change_bps = Some(change);
                if change > max_rise || change < -tolerance {
                    return Err(TailzError::ImpossibleMove);
                }
            }
        }
    }

    // Rule 6: compare with what the token actually sells for.
    let mut safe_price = official;
    let mut selling_price = None;
    let mut selling_at = None;
    let mut gap_bps = 0;
    if let Selling::Feed(selling) = &config.selling {
        let feed = Sep40Client::new(env, &selling.feed);
        let decimals = source_decimals(&feed).ok_or(TailzError::SellingPriceStale)?;
        let raw = match feed.try_lastprice(&selling.asset) {
            Ok(Ok(Some(p))) => p,
            _ => return Err(TailzError::SellingPriceStale),
        };
        if raw.timestamp > now {
            return Err(TailzError::BadTimestamp);
        }
        if now - raw.timestamp > selling.max_age_secs {
            return Err(TailzError::SellingPriceStale);
        }
        let price = to_decimals(raw.price, decimals)?;
        gap_bps = mul_div(official - price, BPS, official)?;
        selling_price = Some(price);
        selling_at = Some(raw.timestamp);
        if gap_bps >= config.block_gap_bps as i128 {
            return Err(TailzError::PriceGap);
        }
        if price < safe_price {
            safe_price = price;
        }
    }

    // Rule 7: a small discount while the bond market is closed. Never a block:
    // blocking all weekend would freeze lending pools and their liquidations.
    let market_open =
        calendar::is_business_day(calendar::day(now), &holidays) && !config.force_closed;
    let mut closed_discount_bps = 0;
    if !market_open && config.closed_discount_bps > 0 {
        closed_discount_bps = config.closed_discount_bps;
        safe_price = mul_div(safe_price, BPS - closed_discount_bps as i128, BPS)?;
    }

    // Never report a price that isn't positive (Blend requires > 0).
    if safe_price <= 0 {
        return Err(TailzError::MissingPrice);
    }

    Ok(Check {
        safe_price,
        official_price: official,
        official_at,
        selling_price,
        selling_at,
        gap_bps,
        change_bps,
        closed_discount_bps,
        market_open,
        last_due,
        next_due,
    })
}

fn validate(env: &Env, config: &AssetConfig) -> Result<(), TailzError> {
    let me = env.current_contract_address();
    let selling_ok = match &config.selling {
        Selling::Feed(s) => s.max_age_secs > 0 && s.feed != me,
        Selling::Off => true,
    };
    let ok = config.official.feed != me
        && selling_ok
        && config.publish_hour_utc < 24
        && config.grace_secs <= 3 * calendar::DAY_SECS
        && config.max_apy_bps <= 10_000
        && config.move_tolerance_bps <= 10_000
        && config.block_gap_bps > 0
        && config.block_gap_bps <= 10_000
        && config.closed_discount_bps < 10_000;
    if ok { Ok(()) } else { Err(TailzError::InvalidConfig) }
}

/// The newest record strictly older than the current official price.
fn previous_record(feed: &Sep40Client, asset: &Asset, current_at: u64) -> Option<PriceData> {
    let records = match feed.try_prices(asset, &2) {
        Ok(Ok(Some(v))) => v,
        _ => return None,
    };
    let mut best: Option<PriceData> = None;
    for record in records.iter() {
        let newer = best.as_ref().is_none_or(|b| record.timestamp > b.timestamp);
        if record.timestamp < current_at && newer {
            best = Some(record);
        }
    }
    best
}

fn source_decimals(feed: &Sep40Client) -> Option<u32> {
    match feed.try_decimals() {
        Ok(Ok(d)) => Some(d),
        _ => None,
    }
}

fn to_decimals(price: i128, from: u32) -> Result<i128, TailzError> {
    if from > MAX_SOURCE_DECIMALS {
        return Err(TailzError::BadDecimals);
    }
    if from <= DECIMALS {
        price
            .checked_mul(10i128.pow(DECIMALS - from))
            .ok_or(TailzError::BadDecimals)
    } else {
        Ok(price / 10i128.pow(from - DECIMALS))
    }
}

/// `a * b / c` without silent overflow.
fn mul_div(a: i128, b: i128, c: i128) -> Result<i128, TailzError> {
    a.checked_mul(b)
        .and_then(|x| x.checked_div(c))
        .ok_or(TailzError::BadDecimals)
}

fn bump(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
}

fn require_admin(env: &Env) {
    let admin: Address = env.storage().instance().get(&DataKey::Admin).unwrap();
    admin.require_auth();
}

fn assets(env: &Env) -> Vec<Asset> {
    env.storage()
        .instance()
        .get(&DataKey::Assets)
        .unwrap_or_else(|| Vec::new(env))
}

fn holidays(env: &Env) -> Vec<u32> {
    env.storage()
        .instance()
        .get(&DataKey::Holidays)
        .unwrap_or_else(|| Vec::new(env))
}

mod test;
