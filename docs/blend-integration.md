# Blend integration check (Phase 1, 2026-12-15)

Goal: make sure a Blend pool can use Tailz as its oracle by pasting the Tailz contract address.

Source read: `blend-capital/blend-contracts-v2`, branch `main`.
- `pool/src/pool/pool.rs` (`load_price`, `load_price_decimals`)
- `pool/src/storage.rs` (`PoolConfig`)
- `pool/src/errors.rs`
- `pool/Cargo.toml`, workspace `Cargo.toml`

## What Blend does

| Question | Finding |
|---|---|
| Oracle functions called | Only `decimals()` and `lastprice(asset)`, through `sep_40_oracle::PriceFeedClient` (`sep-40-oracle` 1.2.0, soroban-sdk 22). |
| When `decimals` is read | Once per pool invocation, cached in memory (`price_decimals`), never stored in `PoolConfig`. |
| Asset key | `Asset::Stellar(reserve_token_address)`. Blend never uses `Asset::Other`. |
| Max price age | Hard-coded and not configurable: `price_data.timestamp + 24 * 60 * 60 < e.ledger().timestamp() \|\| price_data.price <= 0`. Either condition fails with `PoolError::InvalidPrice` (1210). |
| `lastprice` returns `None` | `.unwrap_optimized()`: the pool call fails (no specific PoolError). |
| Other checks | The price must be > 0. There are no deviation or future-timestamp checks. Prices are cached per invocation. |
| `PoolConfig` fields | `oracle`, `min_collateral`, `bstop_rate`, `status`, `max_positions`. There is no oracle age or decimals setting. |

## Decisions for Tailz

1. **List funds by token address.** For Blend pools, a fund is listed on Tailz as `Asset::Stellar(<fund token contract>)`.
   `Asset::Other(Symbol)` still works for other consumers, and the testnet mocks use it.
2. **`lastprice` timestamp = verification time.** Fund prices are published once per business day.
   A Friday price is about 3 days old on Monday morning, so Blend's 24-hour rule would reject it and freeze every pool over every weekend.
   Tailz therefore stamps `lastprice` with the time it verified the price, and its own schedule check (business days, holidays, grace) replaces Blend's 24-hour rule.
   `check()` still exposes the real publish time as `official_at`.
   This means Tailz, not Blend, is responsible for freshness. Say so in the README.
3. **Blocking = `None`.** When a rule blocks, `lastprice` returns `None`, and any Blend action that needs that reserve's price fails.
   That includes liquidations of positions using it. This is the intended fail-safe, but it is also why closed markets get a discount instead of a block.
4. **Always positive.** Tailz never reports a price of zero or less, matching Blend's `price <= 0` rule.
5. **Decimals.** Tailz always reports 14. Blend reads this per invocation, so it never needs to change.

## XDR compatibility

Tailz defines its own copies of the SEP-40 types instead of depending on `sep-40-oracle`, whose soroban-sdk version doesn't match.
Their XDR shape matches the standard:
- `Asset` has the variants `Stellar(Address)` and `Other(Symbol)`
- `PriceData` has the fields `price: i128` and `timestamp: u64`

This is verified by Tailz reading `mock_feed` cross-contract in tests and on testnet. It is **not yet verified against a real Blend pool.**
That is the Phase 5 stretch goal: create a Blend testnet pool whose oracle is Tailz.

## Verified on testnet (testnet-dev deployment)

- Listed `{"Other":"USDY"}` with official price 1.06 and selling price 1.059. `check` returned `safe_price` 1.059, `gap_bps` 9, `change_bps` 1, `market_open` true.
  `lastprice` returned `{"price":"105900000000000","timestamp":<now>}`.
- Froze the official price 10 days back. `check` failed with `Error(Contract, #4)` (`MissedPublish`), and `lastprice` returned `null`.
- Unfreezing restored the price.
