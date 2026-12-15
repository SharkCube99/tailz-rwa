#![no_std]
//! SIMULATED price source for the Tailz testnet demo. It is not a real
//! market feed: an admin sets the prices.
//!
//! It speaks the read side of SEP-40 (`base`, `assets`, `decimals`,
//! `resolution`, `lastprice`, `price`, `prices`), so Tailz reads it exactly
//! like a real feed such as RedStone or Reflector.
//!
//! Each asset holds a current and a previous price.
//! - Live mode (default): the current price is stamped with the ledger's
//!   current time, so the feed never goes stale on its own.
//! - Frozen mode: the current price is stamped `frozen_at`, which is how the
//!   demo simulates a source that stopped publishing.
//! In both modes the previous price is stamped one day before the current one.

use soroban_sdk::{
    Address, BytesN, ContractExecutable, Env, Symbol, Vec, contract, contracterror, contractimpl,
    contracttype, panic_with_error, symbol_short,
};

const DAY_SECS: u64 = 86_400;
const DAY_LEDGERS: u32 = 17_280;
/// Keep the contract alive for 60 days after each use, so the demo survives judging.
const TTL_EXTEND_TO: u32 = 60 * DAY_LEDGERS;
const TTL_THRESHOLD: u32 = TTL_EXTEND_TO - DAY_LEDGERS;
/// i128 holds about 38 decimal digits.
const MAX_DECIMALS: u32 = 38;

/// SEP-40 asset. Variant names are part of the standard's XDR shape.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Asset {
    Stellar(Address),
    Other(Symbol),
}

/// SEP-40 price record. Field names are part of the standard's XDR shape.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

/// What the admin has set for one asset.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Record {
    pub price: i128,
    pub previous_price: i128,
    /// `None` = live mode; `Some(ts)` = frozen at `ts`.
    pub frozen_at: Option<u64>,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Decimals,
    Assets,
    Record(Asset),
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    /// No price has been set for this asset.
    UnknownAsset = 1,
    /// Prices can't be negative.
    InvalidPrice = 2,
    /// More decimals than an i128 can hold.
    InvalidDecimals = 3,
}

#[contract]
pub struct MockFeed;

#[contractimpl]
impl MockFeed {
    pub fn __constructor(env: Env, admin: Address, decimals: u32) {
        if decimals > MAX_DECIMALS {
            panic_with_error!(&env, Error::InvalidDecimals);
        }
        let storage = env.storage().instance();
        storage.set(&DataKey::Admin, &admin);
        storage.set(&DataKey::Decimals, &decimals);
        storage.set(&DataKey::Assets, &Vec::<Asset>::new(&env));
        bump(&env);
    }

    // ----- SEP-40 read interface -----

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
        env.storage().instance().get(&DataKey::Decimals).unwrap()
    }

    pub fn resolution(env: Env) -> u32 {
        bump(&env);
        300
    }

    pub fn lastprice(env: Env, asset: Asset) -> Option<PriceData> {
        bump(&env);
        let record = record(&env, &asset)?;
        Some(current(&env, &record))
    }

    pub fn price(env: Env, asset: Asset, timestamp: u64) -> Option<PriceData> {
        bump(&env);
        let record = record(&env, &asset)?;
        let (now, before) = (current(&env, &record), previous(&env, &record));
        if now.timestamp == timestamp {
            Some(now)
        } else if before.timestamp == timestamp {
            Some(before)
        } else {
            None
        }
    }

    /// Up to two records, newest first.
    pub fn prices(env: Env, asset: Asset, records: u32) -> Option<Vec<PriceData>> {
        bump(&env);
        if records == 0 {
            return None;
        }
        let record = record(&env, &asset)?;
        let mut out = Vec::new(&env);
        out.push_back(current(&env, &record));
        if records >= 2 {
            out.push_back(previous(&env, &record));
        }
        Some(out)
    }

    // ----- admin -----

    /// Set an asset's current and previous price. Keeps its live/frozen mode.
    pub fn set_price(
        env: Env,
        asset: Asset,
        price: i128,
        previous_price: i128,
    ) -> Result<(), Error> {
        require_admin(&env);
        if price < 0 || previous_price < 0 {
            return Err(Error::InvalidPrice);
        }
        let key = DataKey::Record(asset.clone());
        let storage = env.storage().instance();
        let frozen_at = match storage.get::<_, Record>(&key) {
            Some(existing) => existing.frozen_at,
            None => {
                let mut list = assets(&env);
                list.push_back(asset);
                storage.set(&DataKey::Assets, &list);
                None
            }
        };
        storage.set(
            &key,
            &Record {
                price,
                previous_price,
                frozen_at,
            },
        );
        bump(&env);
        Ok(())
    }

    /// `Some(ts)` freezes the asset's current price at `ts`; `None` returns it to live mode.
    pub fn set_frozen(env: Env, asset: Asset, frozen_at: Option<u64>) -> Result<(), Error> {
        require_admin(&env);
        let key = DataKey::Record(asset.clone());
        let mut record = record(&env, &asset).ok_or(Error::UnknownAsset)?;
        record.frozen_at = frozen_at;
        env.storage().instance().set(&key, &record);
        bump(&env);
        Ok(())
    }

    pub fn record(env: Env, asset: Asset) -> Option<Record> {
        bump(&env);
        record(&env, &asset)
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

    /// Replace this contract's code, keeping its address and data.
    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) {
        require_admin(&env);
        env.deployer()
            .update_current_contract(ContractExecutable::Wasm(new_wasm_hash));
    }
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

fn record(env: &Env, asset: &Asset) -> Option<Record> {
    env.storage()
        .instance()
        .get(&DataKey::Record(asset.clone()))
}

fn current(env: &Env, record: &Record) -> PriceData {
    PriceData {
        price: record.price,
        timestamp: record
            .frozen_at
            .unwrap_or_else(|| env.ledger().timestamp()),
    }
}

fn previous(env: &Env, record: &Record) -> PriceData {
    PriceData {
        price: record.previous_price,
        timestamp: current(env, record).timestamp.saturating_sub(DAY_SECS),
    }
}

mod test;
