#![no_std]
//! A deliberately tiny lending pool that stands in for Blend in the Tailz
//! demo. It reads Tailz exactly the way a Blend pool does (`decimals` and
//! `lastprice`), so it shows what "plug Tailz in as your oracle" means.
//!
//! The one difference from Blend: when Tailz reports no price, Blend's call
//! fails, while this pool records the block (`BorrowBlocked` event) and
//! returns `Blocked(reason)`. That gives every blocked attempt a real,
//! successful transaction on Stellar, with no funds moved.
//!
//! There is no repay and no liquidation; both are out of scope for the demo.

use soroban_sdk::{
    Address, BytesN, ContractExecutable, Env, Map, Symbol, Val, contract, contractclient,
    contracterror, contractevent, contractimpl, contracttype, panic_with_error, token,
    xdr::ScErrorType,
};

const BPS: i128 = 10_000;
const DAY_LEDGERS: u32 = 17_280;
/// Keep the contract alive for 60 days after each use, so the demo survives judging.
const TTL_EXTEND_TO: u32 = 60 * DAY_LEDGERS;
const TTL_THRESHOLD: u32 = TTL_EXTEND_TO - DAY_LEDGERS;

/// Block reason for a borrow above the limit. Codes 1-9 are Tailz's own
/// (see `TailzError` in `tailz_feed`).
pub const OVER_LIMIT: u32 = 10;
/// Tailz reported no price but didn't say why. Shouldn't happen.
pub const UNEXPLAINED: u32 = 99;

/// SEP-40 asset. Same XDR shape as the standard and as Tailz.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Asset {
    Stellar(Address),
    Other(Symbol),
}

/// SEP-40 price record. Same XDR shape as the standard and as Tailz.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PriceData {
    pub price: i128,
    pub timestamp: u64,
}

/// The Tailz functions this pool uses. `decimals` and `lastprice` are all a
/// Blend pool calls; `check` is only read to explain a block.
#[contractclient(name = "TailzClient")]
pub trait Tailz {
    fn decimals(env: Env) -> u32;
    fn lastprice(env: Env, asset: Asset) -> Option<PriceData>;
    fn check(env: Env, asset: Asset) -> Result<Val, soroban_sdk::Error>;
}

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    UnknownScenario = 1,
    UnknownFund = 2,
    /// Amounts must be positive.
    InvalidAmount = 3,
    /// The pool doesn't hold enough USDC for this loan.
    ReserveTooLow = 4,
    InvalidConfig = 5,
    MathOverflow = 6,
}

/// A fund the pool accepts as collateral.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FundInfo {
    /// The fund's token contract.
    pub token: Address,
    /// How Tailz lists the fund. For Blend-style use, `Asset::Stellar(token)`.
    pub oracle_asset: Asset,
}

/// What a collateral amount can borrow right now.
#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Limit {
    /// The safe price from Tailz (with Tailz's decimals), or None when blocked.
    pub safe_price: Option<i128>,
    /// 0 when Tailz reported a price; otherwise the Tailz error code.
    pub reason_code: u32,
    /// The most USDC (base units) this collateral can borrow; 0 when blocked.
    pub max_usdc: i128,
    /// USDC (base units) the pool holds.
    pub reserve_usdc: i128,
}

#[contracttype]
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BorrowResult {
    /// Borrowed at this safe price.
    Borrowed(i128),
    /// Blocked for this reason; nothing moved.
    Blocked(u32),
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    Usdc,
    MaxLtvBps,
    /// `Map<Symbol, Address>`: demo scenario -> the Tailz feed it uses.
    Scenarios,
    /// `Map<Symbol, FundInfo>`.
    Funds,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BorrowBlocked {
    #[topic]
    pub user: Address,
    #[topic]
    pub fund: Symbol,
    pub scenario: Symbol,
    pub reason_code: u32,
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Borrowed {
    #[topic]
    pub user: Address,
    #[topic]
    pub fund: Symbol,
    pub scenario: Symbol,
    pub collateral_amount: i128,
    pub usdc_amount: i128,
    pub safe_price: i128,
}

/// A safe price, or the reason there isn't one.
type Price = Result<(i128, u32), u32>;

#[contract]
pub struct DemoLender;

#[contractimpl]
impl DemoLender {
    /// `max_ltv_bps`: the share of collateral value that can be borrowed (8000 = 80%).
    pub fn __constructor(env: Env, admin: Address, usdc: Address, max_ltv_bps: u32) {
        check_ltv(&env, max_ltv_bps);
        let store = env.storage().instance();
        store.set(&DataKey::Admin, &admin);
        store.set(&DataKey::Usdc, &usdc);
        store.set(&DataKey::MaxLtvBps, &max_ltv_bps);
        store.set(&DataKey::Scenarios, &Map::<Symbol, Address>::new(&env));
        store.set(&DataKey::Funds, &Map::<Symbol, FundInfo>::new(&env));
        bump(&env);
    }

    /// How much USDC `collateral_amount` of `fund` can borrow under `scenario`.
    /// Read-only: the dashboard runs it as a simulation, so no wallet is needed.
    pub fn borrow_limit(env: Env, scenario: Symbol, fund: Symbol, collateral_amount: i128) -> Limit {
        bump(&env);
        if collateral_amount < 0 {
            panic_with_error!(&env, Error::InvalidAmount);
        }
        let (feed, info) = lookup(&env, &scenario, &fund);
        let reserve_usdc = usdc_client(&env).balance(&env.current_contract_address());
        match safe_price(&env, &feed, &info.oracle_asset) {
            Ok((price, decimals)) => Limit {
                safe_price: Some(price),
                reason_code: 0,
                max_usdc: max_borrow(&env, &info, collateral_amount, price, decimals),
                reserve_usdc,
            },
            Err(reason_code) => Limit {
                safe_price: None,
                reason_code,
                max_usdc: 0,
                reserve_usdc,
            },
        }
    }

    /// Lock `collateral_amount` of `fund` and borrow `usdc_amount` USDC.
    /// If Tailz reports no safe price, or the amount is over the limit, the
    /// call still succeeds: it records `BorrowBlocked` and moves nothing.
    pub fn borrow(
        env: Env,
        user: Address,
        scenario: Symbol,
        fund: Symbol,
        collateral_amount: i128,
        usdc_amount: i128,
    ) -> BorrowResult {
        user.require_auth();
        bump(&env);
        if collateral_amount <= 0 || usdc_amount <= 0 {
            panic_with_error!(&env, Error::InvalidAmount);
        }
        let (feed, info) = lookup(&env, &scenario, &fund);

        let price = match safe_price(&env, &feed, &info.oracle_asset) {
            Ok((price, decimals)) => {
                if usdc_amount > max_borrow(&env, &info, collateral_amount, price, decimals) {
                    Err(OVER_LIMIT)
                } else {
                    Ok(price)
                }
            }
            Err(reason_code) => Err(reason_code),
        };
        let safe_price = match price {
            Ok(price) => price,
            Err(reason_code) => {
                BorrowBlocked {
                    user,
                    fund,
                    scenario,
                    reason_code,
                }
                .publish(&env);
                return BorrowResult::Blocked(reason_code);
            }
        };

        let me = env.current_contract_address();
        let usdc = usdc_client(&env);
        if usdc.balance(&me) < usdc_amount {
            panic_with_error!(&env, Error::ReserveTooLow);
        }
        token::Client::new(&env, &info.token).transfer(&user, &me, &collateral_amount);
        usdc.transfer(&me, &user, &usdc_amount);
        Borrowed {
            user,
            fund,
            scenario,
            collateral_amount,
            usdc_amount,
            safe_price,
        }
        .publish(&env);
        BorrowResult::Borrowed(safe_price)
    }

    pub fn scenarios(env: Env) -> Map<Symbol, Address> {
        scenarios(&env)
    }

    pub fn funds(env: Env) -> Map<Symbol, FundInfo> {
        funds(&env)
    }

    pub fn usdc(env: Env) -> Address {
        env.storage().instance().get(&DataKey::Usdc).unwrap()
    }

    pub fn max_ltv_bps(env: Env) -> u32 {
        env.storage().instance().get(&DataKey::MaxLtvBps).unwrap()
    }

    // ----- admin -----

    /// Point a demo scenario at a Tailz feed.
    pub fn set_scenario(env: Env, scenario: Symbol, feed: Address) {
        require_admin(&env);
        if feed == env.current_contract_address() {
            panic_with_error!(&env, Error::InvalidConfig);
        }
        let mut all = scenarios(&env);
        all.set(scenario, feed);
        env.storage().instance().set(&DataKey::Scenarios, &all);
    }

    pub fn remove_scenario(env: Env, scenario: Symbol) {
        require_admin(&env);
        let mut all = scenarios(&env);
        if all.remove(scenario).is_none() {
            panic_with_error!(&env, Error::UnknownScenario);
        }
        env.storage().instance().set(&DataKey::Scenarios, &all);
    }

    pub fn set_fund(env: Env, fund: Symbol, info: FundInfo) {
        require_admin(&env);
        if info.token == Self::usdc(env.clone()) || info.token == env.current_contract_address() {
            panic_with_error!(&env, Error::InvalidConfig);
        }
        let mut all = funds(&env);
        all.set(fund, info);
        env.storage().instance().set(&DataKey::Funds, &all);
    }

    pub fn remove_fund(env: Env, fund: Symbol) {
        require_admin(&env);
        let mut all = funds(&env);
        if all.remove(fund).is_none() {
            panic_with_error!(&env, Error::UnknownFund);
        }
        env.storage().instance().set(&DataKey::Funds, &all);
    }

    pub fn set_max_ltv(env: Env, max_ltv_bps: u32) {
        require_admin(&env);
        check_ltv(&env, max_ltv_bps);
        env.storage()
            .instance()
            .set(&DataKey::MaxLtvBps, &max_ltv_bps);
    }

    pub fn admin(env: Env) -> Address {
        env.storage().instance().get(&DataKey::Admin).unwrap()
    }

    pub fn set_admin(env: Env, new_admin: Address) {
        require_admin(&env);
        env.storage().instance().set(&DataKey::Admin, &new_admin);
    }

    pub fn upgrade(env: Env, new_wasm_hash: BytesN<32>) {
        require_admin(&env);
        env.deployer()
            .update_current_contract(ContractExecutable::Wasm(new_wasm_hash));
    }
}

/// Read the price the way Blend does: `lastprice`, then `decimals`.
/// When there's no price, ask Tailz's `check` why.
fn safe_price(env: &Env, feed: &Address, asset: &Asset) -> Price {
    let tailz = TailzClient::new(env, feed);
    match tailz.lastprice(asset) {
        Some(p) if p.price > 0 => Ok((p.price, tailz.decimals())),
        _ => Err(match tailz.try_check(asset) {
            Err(Ok(e)) if e.is_type(ScErrorType::Contract) => e.get_code(),
            _ => UNEXPLAINED,
        }),
    }
}

/// collateral x price x max LTV, in USDC base units, rounded down.
fn max_borrow(env: &Env, info: &FundInfo, collateral: i128, price: i128, price_decimals: u32) -> i128 {
    let fund_decimals = token::Client::new(env, &info.token).decimals();
    let usdc_decimals = usdc_client(env).decimals();
    let ltv = DemoLender::max_ltv_bps(env.clone()) as i128;
    let value = mul_div(env, collateral, price, pow10(env, price_decimals));
    let value = mul_div(env, value, pow10(env, usdc_decimals), pow10(env, fund_decimals));
    mul_div(env, value, ltv, BPS)
}

fn mul_div(env: &Env, a: i128, b: i128, d: i128) -> i128 {
    a.checked_mul(b)
        .and_then(|x| x.checked_div(d))
        .unwrap_or_else(|| panic_with_error!(env, Error::MathOverflow))
}

fn pow10(env: &Env, decimals: u32) -> i128 {
    10i128
        .checked_pow(decimals)
        .unwrap_or_else(|| panic_with_error!(env, Error::MathOverflow))
}

fn lookup(env: &Env, scenario: &Symbol, fund: &Symbol) -> (Address, FundInfo) {
    let feed = scenarios(env)
        .get(scenario.clone())
        .unwrap_or_else(|| panic_with_error!(env, Error::UnknownScenario));
    let info = funds(env)
        .get(fund.clone())
        .unwrap_or_else(|| panic_with_error!(env, Error::UnknownFund));
    (feed, info)
}

fn check_ltv(env: &Env, max_ltv_bps: u32) {
    if max_ltv_bps == 0 || max_ltv_bps as i128 >= BPS {
        panic_with_error!(env, Error::InvalidConfig);
    }
}

fn usdc_client(env: &Env) -> token::Client<'_> {
    token::Client::new(env, &DemoLender::usdc(env.clone()))
}

fn scenarios(env: &Env) -> Map<Symbol, Address> {
    env.storage().instance().get(&DataKey::Scenarios).unwrap()
}

fn funds(env: &Env) -> Map<Symbol, FundInfo> {
    env.storage().instance().get(&DataKey::Funds).unwrap()
}

fn bump(env: &Env) {
    env.storage()
        .instance()
        .extend_ttl(TTL_THRESHOLD, TTL_EXTEND_TO);
}

fn require_admin(env: &Env) {
    let admin: Address = env.storage().instance().get(&DataKey::Admin).unwrap();
    admin.require_auth();
    bump(env);
}

mod test;
