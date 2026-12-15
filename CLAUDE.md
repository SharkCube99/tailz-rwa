# Tailz: Safe Prices for Tokenized Funds on Stellar

Hackathon build. Target: ship before 2026-12-29 (confirm the official deadline and its time zone). Domain: **tailz.xyz**.
This file supersedes the original "SafeRoute RWA — Claude Code Build Guide" PDF. See History at the end.

Name note: the user has a separate, unrelated Solana project also called Tailz, a swipe game at `C:\dev\tailz` (tailz.world). Never touch it.
When this project is published to GitHub, use a distinct repo name such as `tailz-rwa`.

## Product
**One line:** Tailz is a price feed for tokenized funds (tokenized Treasury funds such as USDY and USTRY) that a lending app on Stellar can plug in by pasting one address.
It only reports a price when that price is safe to lend against.

**Problem:**
- Over $3B of RWAs sit on Stellar, but Blend pools that can accept them held only about $2M (2026 reports). Pricing is a named bottleneck.
- Generic oracle guards are built for crypto prices that update every few seconds. Tokenized funds behave differently:
  - they publish an official price once per business day
  - they drift slowly with yield
  - they can sell below that price when liquidity is thin
- The cost of getting this wrong is real: in Feb 2026 the YieldBlox incident drained about $10M from a Blend pool through a manipulated thin-market price.

**Who uses it:**
- Lending pool creators, for example on Blend. They set up pools by choosing an oracle address and don't write contracts.
  Blend needs only `lastprice` + `decimals` (SEP-40). Tailz is itself a SEP-40 feed, so a pool creator can list a fund token safely without code.
- Developers of other Stellar apps that value fund tokens: wallets, vaults, aggregators.
- Fund issuers who want their token accepted as collateral.

**Prior art.** Name it in the README and say how Tailz differs.
- `safe-oracle` (a Rust library, v0.4.0, June 2026, unaudited):
  - checks staleness (300s), 20% spikes, 5% cross-source disagreement, thin liquidity, plus a circuit breaker
  - reads Reflector only and is compiled into your own contract
  - has no fund-specific rules
- Alula: a SEP-40 median aggregator with a circuit breaker, crypto-oriented.
- Blend's `oracle-aggregator` example: routes assets to oracles, and an admin can block an asset. Unaudited.
- Other chains: Liquity's main/backup oracle fallback, Aave's capped prices for yield-bearing assets (CAPO), Mento's circuit breakers.
- **Tailz's difference:**
  - fund-aware rules: the publishing schedule, a change cap based on yield, the gap between the official price and the selling price, and the market calendar
  - it is itself a SEP-40 feed that other apps point at

**Honest limits (say these in the README):**
- It's hackathon code and unaudited.
- If both sources are wrong in the same way, Tailz can't tell.
- The thresholds are per-asset settings.
- A strong team could build this themselves. Tailz's value is a shared, fund-aware standard for the many pools that won't.

## Stack & Commands
- Contracts: Rust / Soroban in `contracts/` (Cargo workspace `contracts/*`). soroban-sdk 28.0.0, Rust 1.93.0 (pinned in `rust-toolchain.toml`), edition 2024.
  OpenZeppelin `stellar-tokens`, `stellar-access` and `stellar-macros` 0.8.0 are already workspace dependencies.
- Frontend: React + Vite + TypeScript in `app/`. Pages are in `app/src/pages`, components in `app/src/components`.
  The wallet comes from `@stellar-scaffold/app-lib` via `app/src/providers/WalletProvider.tsx` and `app/src/hooks/useWallet.ts`.
- Generated contract clients: `app-lib/clients/<contract>/`, imported as `@stellar-scaffold/app-lib/clients`.
  NEVER hand-edit them; `stellar scaffold build` and `watch` regenerate them. They are gitignored.
- Scaffold config: `scaffold.yml` (version 2) lists the networks, accounts, and the contracts per network.
- Network selection: `STELLAR_NETWORK` in `app/.env` (gitignored). Frontend-visible values must be prefixed `PUBLIC_`.
- Test contracts: `cargo test`. Run it after every contract change; all tests must pass before moving on.
- Build, deploy for the selected network and generate clients: `stellar scaffold build`.
- Dev server: `npm run dev` (runs `stellar scaffold watch` and Vite together).
- Frontend checks: `npm run build --workspace app`, `npm run lint`. Playwright tests are in `e2e/`.
- Windows: run `stellar scaffold ...` and `scripts/*.sh` in **Git Bash**, not PowerShell.
  PATH needs `~/.cargo/bin` and `C:\Program Files (x86)\Stellar CLI`.
- Docker is NOT installed. Never build for the `local` network.
- Never print, log, commit or hardcode a secret key. Only public values go in `.env` and `scaffold.yml`.

## Networks & Deployment Flow
- `testnet-dev` is the contract dev loop. It extends `testnet` with `allow-deploy: true`, and deploys are signed by the `dev` identity (`stellar keys address dev`).
  Workspace contracts listed under `testnet-dev` in `scaffold.yml` (`mock_feed`, `tailz_feed`) redeploy on `build` and `watch`. Switch `app/.env` to it only while changing contracts.
- Since Phase 3, `app/.env` sets `STELLAR_NETWORK=testnet`. `npm run dev` then only generates clients for the release deployment; it never redeploys.
- `testnet` is the release deployment that judges see. It is made deliberately by `scripts/deploy_testnet.sh` (Git Bash, about 10 minutes, about 70 transactions signed by `dev`).
  - Each run deploys a fresh full set: 2 simulated sources, 3 tokens, 6 Tailz feeds (one per scenario) and the pool.
  - It writes every ID to `app/src/deployments/testnet.json` (committed; the frontend reads the non-default instances from it) and to `DEPLOYED_CONTRACTS.md`.
  - It rewrites everything in `scaffold.yml` from `contracts:` down: one `testnet: { type: contract, source: C... }` per contract type (`tailz_feed` = the `normal` feed, `mock_feed` = the official source, `demo_token` = Test USDY, `demo_lender`).
    `scaffold.yml` allows one client per name, so the other instances exist only in the JSON. The frontend builds them from the same generated client class with a different `contractId`.
  - It ends with `STELLAR_NETWORK=testnet stellar scaffold build`, which generates those four clients.
  - CLI output goes to `target/deploy_testnet.log`. Shared helpers are in `scripts/lib/common.sh`.
- `scripts/smoke_testnet.sh` runs every scenario for both funds.
  - Read-only checks verify each result against its scenario. Then it sends a real borrow (`normal`) and three blocked borrows (`crash`, `missed`, `jump`).
  - It appends values and transaction links to `DEPLOYED_CONTRACTS.md` and exits 1 on any mismatch.
  - It borrows as `dev` and claims from the faucet only if the 24h wait has passed.
- `.gitattributes` keeps `*.sh` files LF. This machine's git converts line endings to CRLF on checkout, which breaks bash.
- Hosting at tailz.xyz (Vercel or Render): the generated clients are gitignored, and the hosted build has no Stellar CLI.
  Either generate the clients in CI, or commit a release copy of them. Decide in Phase 4 and document it in the README.

## Template Leftovers
- Removed in Phase 1:
  - the three sample contracts and their `scaffold.yml` entries
  - `GuessTheNumber.tsx` and its styles
  - the guess e2e spec
  - the guess-specific CI workflows (`contract-release.yml`, `contract-upgrade.yml`)
- `app/src/pages/Home.tsx` is a plain Tailz placeholder until Phase 4.
- Still template and unreviewed: `.github/workflows/build.yml`, `dapp-ipfs.yml`, `pg-atlas-sbom.yml`, and the `.github/dependabot.yml` ignore list. Review them before relying on CI.

## Architecture

### 1. `contracts/tailz_feed`: the product
A SEP-40 price feed that reads other feeds and applies fund-aware rules. One instance serves many assets, and each asset has its own config.

**SEP-40 interface (what Blend and other apps call):**
- `base() -> Asset`: USD, i.e. `Asset::Other(Symbol("USD"))`.
- `assets() -> Vec<Asset>`: the listed funds.
- `decimals() -> u32`: always 14. Tailz converts every source to 14 decimals.
- `resolution() -> u32`: 86400, the daily official price. Confirm in the Blend check that nothing depends on it.
- `lastprice(asset) -> Option<PriceData>`:
  - `Some(safe price)` only when every rule passes; `None` when any rule blocks.
  - The timestamp is the time Tailz **verified** the price, not the fund's publish time.
    Blend rejects prices older than 24h, which would freeze pools every weekend; Tailz's schedule check does the freshness work instead.
    `check` exposes the real publish time (`official_at`).
- **Asset keys:** list funds for Blend as `Asset::Stellar(<fund token contract>)`, because that is how Blend asks. `Asset::Other(Symbol)` also works.
- `price(asset, timestamp)` and `prices(asset, records)` return `None`. Tailz is a live gate, not a price history. Document this.

**Detailed view (for apps and the dashboard):**
- `check(asset) -> Result<Check, TailzError>`, where `Check { safe_price, official_price, official_at, selling_price: Option<i128>, selling_at: Option<u64>, gap_bps, change_bps: Option<i128>, closed_discount_bps, market_open, last_due, next_due }`.
- `lastprice` is exactly `check` mapped to `Option`.

**Admin and config:**
- `__constructor(admin)`. Admin-only (`admin.require_auth()`): `set_asset(asset, AssetConfig)`, `remove_asset(asset)`, `set_holidays(Vec<u32>)`.
  Holidays are UTC day numbers (`ts / 86400`), loaded with the US bond-market holiday list.
- `AssetConfig` fields:
  - `official: { feed: Address, asset: Asset, history: bool }`: the fund's official price source (SEP-40).
    Mainnet: RedStone. Testnet: `mock_feed`. `history` means the source supports `prices(asset, 2)`.
  - `selling: Selling`, either `Selling::Off` or `Selling::Feed({ feed: Address, asset: Asset, max_age_secs: u64 })`: a SEP-40 source for what the token actually sells for.
    It's an enum because soroban-sdk 28 can't convert an `Option` of a custom struct inside a `#[contracttype]`.
  - `publish_hour_utc: u32` and `grace_secs: u64`: when the official price is due each business day, plus allowed lateness.
  - `max_apy_bps: u32` and `move_tolerance_bps: u32`: the yield-based change cap.
  - `block_gap_bps: u32`: how far the selling price may fall below the official price before blocking. Default 500 (5%).
  - `closed_discount_bps: u32`: discount applied while the bond market is closed. Default 25.
  - `force_closed: bool`: demo override for a simulated weekend.

**Rules, in order.** Each failure has a stable `#[contracterror] #[repr(u32)]` code.
1. `NotListed = 1`: the asset isn't configured.
2. `MissingPrice = 2`: the official source returns `None`.
3. Convert every source price to 14 decimals using that source's `decimals()`. Never assume a value, and use checked i128 math.
   A source reporting more than 18 decimals -> `BadDecimals = 3`.
4. **On-schedule check.**
   - Let T be the most recent business-day due time (`publish_hour_utc`) with `T + grace_secs <= now`.
     Skip Saturdays, Sundays and holidays, looking back at most 10 days.
   - `official_at < T - grace_secs` -> `MissedPublish = 4`. A timestamp in the future -> `BadTimestamp = 5`.
   - Day of week: `(ts / 86400 + 4) % 7`, where 0 is Sunday (1970-01-01 was a Thursday).
5. **Yield-based change cap** (only when `official.history`).
   - Read the previous official price with `prices(asset, 2)`.
   - Allowed rise = `max_apy_bps * elapsed / 31_536_000 + move_tolerance_bps`. Allowed fall = `move_tolerance_bps`.
   - Anything outside that range -> `ImpossibleMove = 6`. A Treasury fund that moves 3% in a day is broken or manipulated.
6. **Selling-price gap** (only when `selling` is set).
   - The selling source must be fresh (`max_age_secs`), otherwise `SellingPriceStale = 7`.
   - `gap_bps = (official - selling) * 10_000 / official`. A positive gap means the selling price is below the official price.
   - If `gap_bps >= block_gap_bps` -> `PriceGap = 8`.
   - Otherwise the safe price is `min(official, selling)`: always value at the lower of the two.
7. **Market calendar.**
   - On a weekend, a holiday, or with `force_closed`: set `market_open = false` and reduce the safe price by `closed_discount_bps`.
   - Do NOT block. Blocking for the whole weekend would freeze lending pools, including their liquidations.
8. Return the safe price.

- `InvalidConfig = 9`: settings out of range, or Tailz named as its own source.
- Admin calls from anyone else fail the host's auth check (`require_auth`); there's no Tailz error code for that.
- Every entry point extends the instance-storage TTL, so the demo survives weeks of judging.

**Blend integration (settled in Phase 1; details in `docs/blend-integration.md`).**
- Blend calls only `decimals` and `lastprice`, with `Asset::Stellar(token)`.
- It hard-codes a 24h max age and requires `price > 0`.
- A `None` makes the pool call fail.
- Not yet tested against a real Blend pool; that's the Phase 5 stretch goal.

### 2. `contracts/mock_feed`: simulated sources, testnet only
- SEP-40 read interface, including `prices(asset, records)`, which returns up to 2 records (the current one and the previous one).
- `__constructor(admin, decimals)`, with decimals up to 38. Admin-only setters:
  - `set_price(asset, price, previous_price)`: zero is allowed, to simulate a collapsed price; negative is rejected.
  - `set_frozen(asset, frozen_at: Option<u64>)`
- Read-only `record(asset)` returns the raw settings.
- **Live mode:** the current record's timestamp is the ledger's current time, and the previous record is 86400s earlier. It never goes stale on its own.
- **Frozen mode:** the current record is at `frozen_at`, and the previous one 86400s before that.
- Deploy one official mock (14 decimals) and one selling mock (7 decimals, so the conversion code is exercised).
  Give each scenario its own asset key (e.g. `USDY_JUMP`). Each scenario's `tailz_feed` instance lists the fund as `Asset::Stellar(<Test USDY token>)` and points it at that scenario's key.
- This data is SIMULATED. Label it that way in the UI, the README and the deploy output.

### 3. `contracts/demo_token`: test tokens judges can get themselves
- A SEP-41 token built on `stellar-tokens` (`FungibleToken` with `Base`). `__constructor(admin, name, symbol, decimals, faucet_amount)`; use 7 decimals.
- `faucet(to)` mints `faucet_amount` at most once per address per day.
  - `to` must sign, so nobody can use up someone else's daily claim.
  - A second claim within 24h fails with `ClaimedRecently = 1`. A faucet amount of 0 turns it off (`FaucetClosed = 2`); Test USDC uses that.
  - `next_claim(to)` tells the UI when a claim is allowed again. It emits `FaucetClaimed { to, amount }`.
  - The claim time is kept in temporary storage, so it costs no lasting rent.
- `mint(to, amount)` is admin-only, for funding the lender's reserve. Also admin-only: `set_faucet_amount`, `set_admin`, `upgrade`.
- `total_supply` isn't exposed (SEP-41 doesn't define it).
- Use plain Soroban tokens, not classic Stellar assets: classic assets need a trustline in the user's wallet first.
- Deploy "Test USDY", "Test USTRY" and "Test USDC". None is affiliated with Ondo, Etherfuse or Circle.
- BENJI is left out of the demo. It is a registered fund with restricted holders, so it doesn't fit the open lending-pool story.
  Mention it in the README as future work, with that caveat.

### 4. `contracts/demo_lender`: shows the plug-in story
A deliberately tiny lending pool that stands in for Blend and reads Tailz exactly the way Blend would.
- Talk to Tailz through a `#[contractclient]` trait defined in this contract (`decimals`, `lastprice`, `check`).
  - `check` is declared as returning `Result<Val, soroban_sdk::Error>`, so the pool reads the error code without copying Tailz's error list.
  - The pool keeps its own copies of the SEP-40 `Asset` and `PriceData` (same XDR shape).
- `__constructor(admin, usdc, max_ltv_bps)`. `max_ltv_bps` must be between 1 and 9999; use 8000.
- Admin config:
  - scenario feeds: `set_scenario(scenario: Symbol, feed)` and `remove_scenario`, kept as `Map<Symbol, Address>`
  - funds: `set_fund(fund: Symbol, FundInfo { token, oracle_asset: Asset })` and `remove_fund`. The USDC token can't be a fund.
  - `set_max_ltv`, `set_admin`, `upgrade`
  - The USDC reserve is whatever USDC the pool holds; fund it with `demo_token.mint`.
- Funds and scenarios are named by `Symbol` (e.g. `USDY`, `normal`); the frontend passes those names.
- `borrow_limit(scenario, fund, collateral_amount) -> Limit { safe_price: Option<i128>, reason_code, max_usdc, reserve_usdc }` is read-only. The frontend runs it through simulation, so no wallet is needed. `reason_code` is 0 when not blocked.
- `borrow(user, scenario, fund, collateral_amount, usdc_amount) -> BorrowResult` (`Borrowed(safe_price)` or `Blocked(reason_code)`):
  1. `user.require_auth()`. Both amounts must be positive (`InvalidAmount`).
  2. Read `lastprice`, the same SEP-40 path Blend uses. If it returns `None`:
     - call `check` to get the reason code (`UNEXPLAINED = 99` if it gives none)
     - emit `BorrowBlocked { user, fund, scenario, reason_code }` and return `Blocked(code)`

     This produces a real, successful transaction that records the block, with no funds moved.
  3. The limit is collateral x safe price x `max_ltv_bps`, converted between the oracle's and both tokens' decimals and rounded down. If `usdc_amount` is over the limit, emit `BorrowBlocked` with `OVER_LIMIT = 10` and return.
  4. Otherwise, transfer the collateral in and the USDC out, and emit `Borrowed { user, fund, scenario, collateral_amount, usdc_amount, safe_price }`.
     If the reserve is too small, the call fails with `ReserveTooLow`; that isn't a protection block.
- Errors: `UnknownScenario = 1`, `UnknownFund = 2`, `InvalidAmount = 3`, `ReserveTooLow = 4`, `InvalidConfig = 5`, `MathOverflow = 6`.
  These are the pool's own errors, separate from the block reason codes.
- No repay and no liquidation; both are out of scope. Say so in the README.
- Define events with `#[contractevent]`. Every entry point extends the instance-storage TTL.

## Demo Scenarios ("Break-It" panel)
Fixed setups, not one shared setup that anyone can change. Each scenario is its own `tailz_feed` instance (same code), pointing at its own mock keys.

| Scenario | Setup | Result | Primary UI |
|---|---|---|---|
| `normal` | official price on schedule; selling price 0.1% below it | full value (the lower of the two) | Price Verified |
| `thin` | selling price 2% below official | valued at the selling price | Valued at the Lower Selling Price |
| `crash` | selling price 8% below official | blocked, `PriceGap` | Blocked: Selling Price Far Below Official Price |
| `missed` | official price frozen 10 days ago | blocked, `MissedPublish` | Blocked: Today's Official Price Is Missing |
| `jump` | official price +3% vs the previous day | blocked, `ImpossibleMove` | Blocked: Price Moved Too Fast for This Fund |
| `weekend` | `force_closed = true` (simulated) | value minus the closed-market discount | Weekend: Small Safety Discount Applied |

- The dashboard toggles only choose the scenario. No admin key is in the browser, and judges can't interfere with each other.
- For the demo video, `scripts/flip_scenario.sh` can change the live `normal` setup on-chain from the CLI with the admin key. Reset it afterwards.

## Testnet Honesty
- No testnet feed covers USDY or USTRY, so fund prices on testnet are simulated. Label them that way everywhere.
- **Path to mainnet:**
  - The official source is RedStone's SEP-40 contract (it covers USDY since August 2026, and USTRY).
  - The selling source is a SEP-40 feed of the token's Stellar DEX price, if one lists it, or a pool adapter. That adapter is future work; don't claim it exists.
- RedStone has no SEP-40 contract on testnet, only a non-SEP-40 adapter. Never claim RedStone is live on testnet.
- Reflector's testnet feeds may be used only for assets they cover (for example, a USDC reference price), and must be labeled.
- A simulation is not a transaction. Simulated results say "Checked, nothing was sent". Only submitted transactions get an explorer link.
- Testnet is reset from time to time. `scripts/deploy_testnet.sh` must redeploy and reseed everything in one command.
- Cite sources for market figures in the README. RWA value on Stellar is about $3B per 2026 reports; don't say $5B.

## UI Language Rule (STRICT)
- Brand: **Tailz**, with the tagline "Safe prices for tokenized funds".
- No jargon on primary cards. That rules out "BPS", "SEP-40", "XDR", "NAV", "oracle", "LTV", "haircut", "slippage", "simulation" and "median".
- Use this exact mapping (developer drawer -> primary UI):

  | Technical reality | Primary UI label |
  |---|---|
  | `lastprice` passed, no discount | Price Verified (official price checked against what it sells for) |
  | `min(official, selling)` used | Valued at the Lower Selling Price |
  | `PriceGap` | Blocked: Selling Price Far Below Official Price (X% lower) |
  | `MissedPublish` | Blocked: Today's Official Price Is Missing (last one N days ago) |
  | `ImpossibleMove` | Blocked: Price Moved Too Fast for This Fund (X% in a day) |
  | `SellingPriceStale` | Blocked: Selling Price Is Outdated |
  | closed-market discount | Weekend: Small Safety Discount Applied (X%) |
  | LTV limit | You can borrow up to $X |
  | `borrow_limit` simulation | Checked - nothing was sent yet |
  | submitted `Borrowed` | Done on Stellar -> View receipt |
  | submitted `BorrowBlocked` | Blocked for your protection - recorded on Stellar -> View record |

- "Estimated annual return" has no on-chain source. Hardcode it and mark it "illustrative".
- Contract IDs, transaction hashes, error codes and raw values appear ONLY in the collapsible "Under the Hood (For Judges & Devs)" drawer.
  The drawer also holds the "Use Tailz in your pool" box: the feed address and a one-line integration note.
- A wallet connection is needed only for a real borrow. Prices, limits and the Break-It demo work without one.

## Dashboard Layout (Phase 4)
1. **Top:** the Tailz header and fund cards (Test USDY, Test USTRY). Each card shows the safe price, its status, one sentence on why, and a "Simulated price source" tag.
2. **Middle, "Borrow against your fund":** pick a fund and an amount, see "You can borrow up to $X", then "Try it on Stellar".
3. **Right:** the six Break-It scenario buttons.
4. **Bottom:** the "Under the Hood" drawer and "For lending apps: one address to plug in".

## Required Tests
- `tailz_feed`:
  - happy path returns `min(official, selling)` at 14 decimals; sources with different decimals are converted correctly
  - schedule:
    - an on-time price passes; a missed publish is blocked
    - a Friday price is accepted on Saturday, on Sunday, and on Monday before that day's due time
    - holidays are skipped; a future timestamp is rejected
  - change cap: a move within the yield passes; +3% in a day is blocked; -1% is blocked
  - gap:
    - under the threshold, the asset is valued at the selling price; at or over it, it's blocked
    - a stale selling price is blocked
    - a selling price above the official price uses the official price
  - a closed market applies the discount and does not block
  - asset not listed; missing price
  - a non-admin cannot change config
  - `lastprice` returns `None` exactly when `check` returns `Err`
- `demo_lender`:
  - each block reason emits `BorrowBlocked` and moves no funds
  - a borrow over the limit is blocked
  - the happy path moves exact amounts
  - `require_auth` is enforced
- `demo_token`: the faucet mints the fixed amount; a second claim within 24h fails.

## Build Phases
1. **Done 2026-12-15.**
   - `mock_feed` (7 tests) and `tailz_feed` (28 tests) are built.
   - The template leftovers are removed, and the Blend check is written up.
   - Both contracts are deployed through `testnet-dev` and verified live with the CLI.
   - To redeploy after a change, run `STELLAR_NETWORK=testnet-dev stellar scaffold build`. The CLI aliases are `rwa-price-guard-mock_feed` and `rwa-price-guard-tailz_feed`.
2. **Done 2026-12-15.**
   - `demo_token` (8 tests) and `demo_lender` (13 tests, against the real `tailz_feed`, `mock_feed` and `demo_token`) are built. The workspace has 56 tests.
   - On testnet, a throwaway token and pool were wired to the Phase 1 Tailz feed. A borrow moved exact amounts, a frozen official price gave `Blocked(4)` in a successful transaction, and a second faucet claim failed.
   - Those throwaway contracts aren't in `scaffold.yml`; Phase 3's script deploys the real set.
   - Test gotcha: `env.events().all()` and `env.auths()` cover only the most recent contract call, so read them before any other call (even a balance read).
3. **Done 2026-12-15.**
   - `scripts/deploy_testnet.sh` and `scripts/smoke_testnet.sh` are written (see Networks & Deployment Flow).
   - The release set was deployed on testnet at 2026-12-15T17:45Z. The smoke test passed every check, and its transaction links are in `DEPLOYED_CONTRACTS.md`.
   - Simulated prices: Test USDY 1.12, Test USTRY 1.05. Tailz settings: official price due 21:00 UTC with 4h grace, growth up to 6%/yr plus 0.5% tolerance, block at a 5% gap, 0.25% closed-market discount.
     Holidays: 2026-12-25, 2027-01-01, 2027-01-18, 2027-02-15.
   - Not done yet: `scripts/flip_scenario.sh` (for the demo video, Phase 5).
   - **For Phase 4:**
     - Build each non-default instance with `new Client({ ...options, contractId })` from the generated package, with IDs from `app/src/deployments/testnet.json`. This was checked against testnet.
     - The generated client turns Tailz errors into the contract's doc-comment message (e.g. "The selling price is too far below the official price.").
     - For UI labels, use the pool's numeric `reason_code` with the UI mapping table, not those messages.
     - Contracts expire 60 days after their last on-chain use; simulations don't count. Rerun the deploy script if the demo sits idle that long.
4. Dashboard, following the UI rules above. Deploy it at tailz.xyz (see Hosting above).
5. README: the prior-art comparison, contract IDs and hashes at the top, a 3-step run guide, the Live vs. Simulated table, and the honest limits. Then a 2-minute demo video; record it before polishing the README.
   Stretch goal: a real Blend testnet pool that uses Tailz as its oracle.

## History
- The project started as "SafeRoute RWA" (PDF build guide). On 2026-12-15 it was repositioned as Tailz, after finding that generic oracle guards already exist on Stellar.
- Fixes from the first review still apply:
  - freshness judged by the publishing schedule
  - mock prices that don't go stale on their own
  - blocks recorded through events instead of reverts
  - fixed demo scenarios
  - real token transfers
  - no caller-supplied liquidity
  - honest live vs. simulated labels
- Dropped from the PDF: the cash-out router (replaced by `demo_lender`), BENJI as a demo asset, and Pyth.
- Environment notes: `stellar keys generate` has no `--global` flag in Stellar CLI 30 (keys are global by default). Scaffold defaults to the `local` (Docker) network; this project uses `testnet-dev`.
