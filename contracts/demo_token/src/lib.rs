#![no_std]
//! SIMULATED test token for the Tailz demo: "Test USDY", "Test USTRY" and
//! "Test USDC". None is affiliated with Ondo, Etherfuse or Circle, and none
//! has any value.
//!
//! A standard SEP-41 token (from OpenZeppelin's `stellar-tokens`), plus:
//! - `faucet(to)`: anyone can claim a fixed amount, once per address per day,
//!   so judges can get tokens without asking anyone.
//! - `mint(to, amount)`: admin only, to fund the demo lender's reserve.
//!
//! It's a plain Soroban token, not a classic Stellar asset, so wallets don't
//! need a trustline first.

use soroban_sdk::{
    Address, BytesN, ContractExecutable, Env, MuxedAddress, String, contract, contracterror, contractevent,
    contractimpl, contracttype, panic_with_error,
};
use stellar_tokens::fungible::{Base, FungibleToken};

const DAY_SECS: u64 = 86_400;
const DAY_LEDGERS: u32 = 17_280;
/// Keep the contract alive for 60 days after each use, so the demo survives judging.
const TTL_EXTEND_TO: u32 = 60 * DAY_LEDGERS;
const TTL_THRESHOLD: u32 = TTL_EXTEND_TO - DAY_LEDGERS;
/// A claim record only needs to outlive the 24h wait. Two days of ledgers
/// covers slower-than-usual ledger closes.
const CLAIM_TTL: u32 = 2 * DAY_LEDGERS;
/// i128 holds about 38 decimal digits.
const MAX_DECIMALS: u32 = 38;

#[contracterror]
#[derive(Copy, Clone, Debug, Eq, PartialEq, PartialOrd, Ord)]
#[repr(u32)]
pub enum Error {
    /// This address already claimed in the last 24 hours.
    ClaimedRecently = 1,
    /// The faucet is turned off (amount 0) for this token.
    FaucetClosed = 2,
    /// Amounts must be positive; decimals must fit in an i128.
    InvalidAmount = 3,
}

#[contracttype]
#[derive(Clone)]
enum DataKey {
    Admin,
    FaucetAmount,
    /// When an address last claimed (temporary storage: it can expire after a day).
    LastClaim(Address),
}

#[contractevent]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FaucetClaimed {
    #[topic]
    pub to: Address,
    pub amount: i128,
}

#[contract]
pub struct DemoToken;

#[contractimpl]
impl DemoToken {
    /// `faucet_amount` is in base units (with `decimals`). Use 0 to turn the faucet off.
    pub fn __constructor(
        env: Env,
        admin: Address,
        name: String,
        symbol: String,
        decimals: u32,
        faucet_amount: i128,
    ) {
        if decimals > MAX_DECIMALS || faucet_amount < 0 {
            panic_with_error!(&env, Error::InvalidAmount);
        }
        Base::set_metadata(&env, decimals, name, symbol);
        let store = env.storage().instance();
        store.set(&DataKey::Admin, &admin);
        store.set(&DataKey::FaucetAmount, &faucet_amount);
        bump(&env);
    }

    /// Mints the fixed demo amount to `to`, at most once per address per day.
    pub fn faucet(env: Env, to: Address) -> i128 {
        to.require_auth();
        bump(&env);
        let amount = Self::faucet_amount(env.clone());
        if amount == 0 {
            panic_with_error!(&env, Error::FaucetClosed);
        }
        let now = env.ledger().timestamp();
        if now < Self::next_claim(env.clone(), to.clone()) {
            panic_with_error!(&env, Error::ClaimedRecently);
        }
        let key = DataKey::LastClaim(to.clone());
        let claims = env.storage().temporary();
        claims.set(&key, &now);
        claims.extend_ttl(&key, CLAIM_TTL, CLAIM_TTL);
        Base::mint(&env, &to, amount);
        FaucetClaimed { to, amount }.publish(&env);
        amount
    }

    /// The earliest time `to` can claim again (0 = now).
    pub fn next_claim(env: Env, to: Address) -> u64 {
        env.storage()
            .temporary()
            .get::<_, u64>(&DataKey::LastClaim(to))
            .map_or(0, |last| last + DAY_SECS)
    }

    pub fn faucet_amount(env: Env) -> i128 {
        env.storage()
            .instance()
            .get(&DataKey::FaucetAmount)
            .unwrap_or(0)
    }

    // ----- admin -----

    /// Admin only: mint any amount, e.g. to fund the demo lender's reserve.
    pub fn mint(env: Env, to: Address, amount: i128) {
        require_admin(&env);
        if amount <= 0 {
            panic_with_error!(&env, Error::InvalidAmount);
        }
        Base::mint(&env, &to, amount);
    }

    pub fn set_faucet_amount(env: Env, amount: i128) {
        require_admin(&env);
        if amount < 0 {
            panic_with_error!(&env, Error::InvalidAmount);
        }
        env.storage().instance().set(&DataKey::FaucetAmount, &amount);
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

/// The standard SEP-41 token interface: balance, transfer, approve, and so on.
#[contractimpl(contracttrait)]
impl FungibleToken for DemoToken {
    type ContractType = Base;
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
