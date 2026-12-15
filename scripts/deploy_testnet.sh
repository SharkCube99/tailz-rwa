#!/usr/bin/env bash
# Deploys the complete Tailz demo to Stellar testnet in one command:
#   - 2 SIMULATED price sources (mock_feed): official prices (14 decimals)
#     and selling prices (7 decimals, so Tailz's conversion is exercised)
#   - 3 demo tokens: Test USDY, Test USTRY (faucet: 1,000 a day) and Test USDC
#   - 6 Tailz feeds, one per demo scenario, each listing both funds
#   - the demo lending pool, with 10,000,000 Test USDC in reserve
# Then it writes every ID to app/src/deployments/testnet.json,
# DEPLOYED_CONTRACTS.md and scaffold.yml (testnet), and regenerates the
# testnet TypeScript clients.
#
# Each run deploys a fresh set: testnet is reset from time to time, and fixed
# scenarios mean judges never share state they can change.
#
# Usage (Git Bash):  scripts/deploy_testnet.sh
# Env:   TAILZ_SOURCE  stellar identity that pays and becomes admin (default: dev)
# Takes about 10 minutes (around 70 transactions). Then run scripts/smoke_testnet.sh.
set -euo pipefail
source "$(dirname "$0")/lib/common.sh"

LOG=target/deploy_testnet.log
mkdir -p target "$(dirname "$DEPLOY_JSON")"
: >"$LOG"
trap 'echo "Deploy failed near line $LINENO. Full CLI output: $LOG" >&2' ERR

# ----- demo settings (all SIMULATED) -----

# Official prices with 14 decimals: Test USDY 1.12, Test USTRY 1.05.
declare -A OFFICIAL_PRICE=([USDY]=112000000000000 [USTRY]=105000000000000)
TOKEN_DECIMALS=7
FAUCET_AMOUNT=10000000000          # 1,000 tokens
USDC_RESERVE=100000000000000       # 10,000,000 Test USDC
MAX_LTV_BPS=8000
# Tailz settings per fund: official price due 21:00 UTC (after the US close)
# with 4h grace, up to 6% a year of growth, 0.5% tolerance, block at a 5%
# gap, 0.25% discount while the market is closed, selling price at most 15
# minutes old.
PUBLISH_HOUR_UTC=21
GRACE_SECS=14400
MAX_APY_BPS=600
MOVE_TOLERANCE_BPS=50
BLOCK_GAP_BPS=500
CLOSED_DISCOUNT_BPS=25
SELLING_MAX_AGE_SECS=900
# US bond market holidays in the judging window, as days since 1970-01-01:
# 2026-12-25, 2027-01-01, 2027-01-18, 2027-02-15.
HOLIDAYS='[20812,20819,20836,20864]'

# How far below the official price each scenario's selling price sits, in bps.
gap_bps() {
  case $1 in
  thin) echo 200 ;;
  crash) echo 800 ;;
  *) echo 10 ;;
  esac
}

# Each fund and scenario gets its own price-source key, e.g. USDY_NORMAL.
key() { echo "${1}_${2^^}"; }

asset_other() { echo "{\"Other\":\"$1\"}"; }
asset_stellar() { echo "{\"Stellar\":\"$1\"}"; }

# Run an admin call (sent as a transaction); output discarded.
admin() { send "$@" >/dev/null || fail "call failed: $*"; }

upload() {
  local hash
  hash=$(cli contract upload --wasm "$WASM_DIR/$1.wasm" --source "$SOURCE" --network "$NETWORK") ||
    fail "upload of $1 failed"
  hash=$(echo "$hash" | tail -1)
  [[ $hash =~ ^[0-9a-f]{64}$ ]] || fail "unexpected upload output for $1: $hash"
  echo "$hash"
}

deploy() {
  local hash=$1 id
  shift
  id=$(cli contract deploy --wasm-hash "$hash" --source "$SOURCE" --network "$NETWORK" -- "$@") ||
    fail "deploy failed: $*"
  id=$(echo "$id" | tail -1)
  is_contract_id "$id" || fail "unexpected deploy output: $id"
  echo "$id"
}

# ----- 1. checks -----

step "Checking tools and the '$SOURCE' identity"
need stellar
need node
need cargo
ADMIN=$(cli keys address "$SOURCE") ||
  fail "no stellar identity named '$SOURCE'. Create one: stellar keys generate $SOURCE --network testnet --fund"
# Friendbot top-up; fails harmlessly when the account is already funded.
cli keys fund "$SOURCE" --network "$NETWORK" >/dev/null || true
echo "Admin and payer: $ADMIN"

# ----- 2. build and upload code -----

step "Building contracts"
cli contract build >/dev/null || fail "contract build failed"

step "Uploading contract code"
H_MOCK=$(upload mock_feed)
H_TOKEN=$(upload demo_token)
H_TAILZ=$(upload tailz_feed)
H_LENDER=$(upload demo_lender)
echo "Uploaded 4 contracts"

# ----- 3. simulated price sources -----

step "Deploying the SIMULATED price sources"
OFFICIAL=$(deploy "$H_MOCK" --admin "$ADMIN" --decimals 14)
SELLING=$(deploy "$H_MOCK" --admin "$ADMIN" --decimals 7)
echo "Official prices: $OFFICIAL"
echo "Selling prices:  $SELLING"

step "Setting simulated prices for 6 scenarios x 2 funds"
NOW=$(date +%s)
for fund in "${FUNDS[@]}"; do
  base=${OFFICIAL_PRICE[$fund]}
  # Yesterday's price: about 1.4 bp lower, i.e. ~5% a year of growth.
  prev=$((base / 100000 * 99986))
  for s in "${SCENARIOS[@]}"; do
    k=$(key "$fund" "$s")
    official=$base
    official_prev=$prev
    if [ "$s" = jump ]; then
      # +3% in a day: far more than a Treasury fund can earn.
      official=$((base / 100 * 103))
      official_prev=$base
    fi
    gap=$(gap_bps "$s")
    selling=$((official * (10000 - gap) / 10000 / 10000000)) # 14 -> 7 decimals
    admin "$OFFICIAL" set_price --asset "$(asset_other "$k")" --price "$official" --previous_price "$official_prev"
    admin "$SELLING" set_price --asset "$(asset_other "$k")" --price "$selling" --previous_price "$selling"
    if [ "$s" = missed ]; then
      # The official source stopped publishing 10 days ago.
      admin "$OFFICIAL" set_frozen --asset "$(asset_other "$k")" --frozen_at $((NOW - 10 * 86400))
    fi
    echo "  $k: official $(fmt_units "$official" 14 4), selling $(fmt_units "$selling" 7 4)"
  done
done

# ----- 4. demo tokens -----

step "Deploying the demo tokens"
declare -A TOKEN
TOKEN[USDY]=$(deploy "$H_TOKEN" --admin "$ADMIN" --name "Test USDY" --symbol tUSDY \
  --decimals "$TOKEN_DECIMALS" --faucet_amount "$FAUCET_AMOUNT")
TOKEN[USTRY]=$(deploy "$H_TOKEN" --admin "$ADMIN" --name "Test USTRY" --symbol tUSTRY \
  --decimals "$TOKEN_DECIMALS" --faucet_amount "$FAUCET_AMOUNT")
USDC=$(deploy "$H_TOKEN" --admin "$ADMIN" --name "Test USDC" --symbol tUSDC \
  --decimals "$TOKEN_DECIMALS" --faucet_amount 0)
echo "Test USDY:  ${TOKEN[USDY]}"
echo "Test USTRY: ${TOKEN[USTRY]}"
echo "Test USDC:  $USDC"

# ----- 5. Tailz feeds -----

tailz_config() {
  local k=$1 closed=$2
  cat <<EOF | tr -d ' \n'
{"official":{"feed":"$OFFICIAL","asset":$(asset_other "$k"),"history":true},
 "selling":{"Feed":{"feed":"$SELLING","asset":$(asset_other "$k"),"max_age_secs":$SELLING_MAX_AGE_SECS}},
 "publish_hour_utc":$PUBLISH_HOUR_UTC,"grace_secs":$GRACE_SECS,"max_apy_bps":$MAX_APY_BPS,
 "move_tolerance_bps":$MOVE_TOLERANCE_BPS,"block_gap_bps":$BLOCK_GAP_BPS,
 "closed_discount_bps":$CLOSED_DISCOUNT_BPS,"force_closed":$closed}
EOF
}

step "Deploying 6 Tailz feeds (one per scenario)"
declare -A TAILZ
for s in "${SCENARIOS[@]}"; do
  id=$(deploy "$H_TAILZ" --admin "$ADMIN")
  TAILZ[$s]=$id
  closed=false
  if [ "$s" = weekend ]; then closed=true; fi
  for fund in "${FUNDS[@]}"; do
    # Listed by token address, the way Blend asks for prices.
    admin "$id" set_asset --asset "$(asset_stellar "${TOKEN[$fund]}")" \
      --config "$(tailz_config "$(key "$fund" "$s")" "$closed")"
  done
  admin "$id" set_holidays --days "$HOLIDAYS"
  echo "  $s: $id"
done

# ----- 6. lending pool -----

step "Deploying the demo lending pool"
LENDER=$(deploy "$H_LENDER" --admin "$ADMIN" --usdc "$USDC" --max_ltv_bps "$MAX_LTV_BPS")
for s in "${SCENARIOS[@]}"; do
  admin "$LENDER" set_scenario --scenario "$s" --feed "${TAILZ[$s]}"
done
for fund in "${FUNDS[@]}"; do
  t=${TOKEN[$fund]}
  admin "$LENDER" set_fund --fund "$fund" --info "{\"token\":\"$t\",\"oracle_asset\":$(asset_stellar "$t")}"
done
admin "$USDC" mint --to "$LENDER" --amount "$USDC_RESERVE"
echo "Lending pool: $LENDER (reserve $(fmt_units "$USDC_RESERVE" 7 0) Test USDC)"

step "Sanity check: borrow limit for 1,000 Test USDY under 'normal'"
limit=$(view "$LENDER" borrow_limit --scenario normal --fund USDY --collateral_amount "$FAUCET_AMOUNT") ||
  fail "borrow_limit failed"
echo "$limit"
[ "$(json_get "$limit" reason_code)" = 0 ] || fail "the normal scenario is blocked right after deploy"

# ----- 7. write the IDs -----

step "Writing $DEPLOY_JSON"
DEPLOYED_AT=$(date -u +%Y-%m-%dT%H:%M:%SZ)
cat >"$DEPLOY_JSON" <<EOF
{
  "_note": "Written by scripts/deploy_testnet.sh. Prices are SIMULATED and the tokens have no value.",
  "network": "testnet",
  "networkPassphrase": "Test SDF Network ; September 2015",
  "rpcUrl": "https://soroban-testnet.stellar.org",
  "deployedAt": "$DEPLOYED_AT",
  "admin": "$ADMIN",
  "simulatedPriceSources": {
    "official": "$OFFICIAL",
    "selling": "$SELLING"
  },
  "tokens": {
    "USDY": "${TOKEN[USDY]}",
    "USTRY": "${TOKEN[USTRY]}",
    "USDC": "$USDC"
  },
  "lender": "$LENDER",
  "tailz": {
    "normal": "${TAILZ[normal]}",
    "thin": "${TAILZ[thin]}",
    "crash": "${TAILZ[crash]}",
    "missed": "${TAILZ[missed]}",
    "jump": "${TAILZ[jump]}",
    "weekend": "${TAILZ[weekend]}"
  }
}
EOF
node -e 'JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"))' "$DEPLOY_JSON" ||
  fail "$DEPLOY_JSON is not valid JSON"

step "Writing scaffold.yml (testnet entries)"
# Everything from the `contracts:` line down is owned by this script.
# scaffold.yml has one client per contract type; the other instances
# (5 more Tailz feeds, 2 more tokens, the selling source) are in $DEPLOY_JSON.
tmp=$(mktemp)
awk '/^contracts:/ { exit } { print }' scaffold.yml >"$tmp"
cat >>"$tmp" <<EOF
contracts:
  # The testnet entries below are written by scripts/deploy_testnet.sh
  # ($DEPLOYED_AT). Each key generates one TypeScript client. Other
  # instances of the same contracts are listed in $DEPLOY_JSON.

  # SIMULATED SEP-40 price source (see CLAUDE.md).
  mock_feed:
    networks:
      testnet-dev:
        type: workspace
        source: mock_feed # the crate's package name
        args:
          admin: \${account.dev}
          decimals: 14
      testnet:
        type: contract
        source: $OFFICIAL # the official-price source

  # The product: a fund-aware SEP-40 price feed.
  tailz_feed:
    networks:
      testnet-dev:
        type: workspace
        source: tailz_feed
        args:
          admin: \${account.dev}
      testnet:
        type: contract
        source: ${TAILZ[normal]} # the 'normal' scenario: the plug-in address

  # Demo tokens (testnet only).
  demo_token:
    networks:
      testnet:
        type: contract
        source: ${TOKEN[USDY]} # Test USDY

  # Demo lending pool (testnet only).
  demo_lender:
    networks:
      testnet:
        type: contract
        source: $LENDER
EOF
mv "$tmp" scaffold.yml

step "Writing $DEPLOYED_MD"
link() { echo "[\`$1\`]($EXPLORER/contract/$1)"; }
{
  cat <<EOF
# Deployed contracts (Stellar testnet)

Written by \`scripts/deploy_testnet.sh\` on $DEPLOYED_AT. Running the script
again deploys a fresh set and rewrites this file.
\`scripts/smoke_testnet.sh\` appends its results below.

> **Simulated data.** No testnet price feed covers USDY or USTRY, so both
> price sources below are mock contracts whose prices an admin sets.
> Test USDY, Test USTRY and Test USDC are demo tokens with no value, not
> affiliated with Ondo, Etherfuse or Circle.

**Plug-in address** (the Tailz feed a lending pool would use as its oracle,
\`normal\` scenario): $(link "${TAILZ[normal]}")

Admin for all contracts: \`$ADMIN\`

## Contracts

| Contract | What it is | ID |
|---|---|---|
| Tailz feed, \`normal\` | Official price on schedule; selling price 0.1% below it | $(link "${TAILZ[normal]}") |
| Tailz feed, \`thin\` | Selling price 2% below official | $(link "${TAILZ[thin]}") |
| Tailz feed, \`crash\` | Selling price 8% below official | $(link "${TAILZ[crash]}") |
| Tailz feed, \`missed\` | Official price last published 10 days before deploy | $(link "${TAILZ[missed]}") |
| Tailz feed, \`jump\` | Official price +3% vs the previous day | $(link "${TAILZ[jump]}") |
| Tailz feed, \`weekend\` | Market treated as closed | $(link "${TAILZ[weekend]}") |
| Demo lending pool | Reads Tailz like Blend; 80% max loan-to-value | $(link "$LENDER") |
| Test USDY | Demo token, faucet 1,000 a day | $(link "${TOKEN[USDY]}") |
| Test USTRY | Demo token, faucet 1,000 a day | $(link "${TOKEN[USTRY]}") |
| Test USDC | Demo token, lent by the pool | $(link "$USDC") |
| Official price source | SIMULATED, 14 decimals | $(link "$OFFICIAL") |
| Selling price source | SIMULATED, 7 decimals | $(link "$SELLING") |

## Simulated prices at deploy time

Official prices: Test USDY $(fmt_units "${OFFICIAL_PRICE[USDY]}" 14 2), Test USTRY $(fmt_units "${OFFICIAL_PRICE[USTRY]}" 14 2) (\`jump\`: 3% higher).
In every scenario except \`missed\`, the sources stay current on their own.

Tailz settings for both funds: official price due ${PUBLISH_HOUR_UTC}:00 UTC on business days with a
4-hour grace period; growth up to 6% a year plus 0.5% tolerance; block when the
selling price is 5% or more below official; 0.25% discount while the market is
closed; selling price at most 15 minutes old. Holidays: 2026-12-25, 2027-01-01,
2027-01-18, 2027-02-15.

Contracts stay alive for 60 days after their last on-chain use. If the demo
sits idle longer than that, run the deploy script again.
EOF
} >"$DEPLOYED_MD"

# ----- 8. clients -----

step "Generating the testnet TypeScript clients"
STELLAR_NETWORK=testnet cli scaffold build >/dev/null ||
  fail "client generation failed (the IDs are already written; retry: STELLAR_NETWORK=testnet stellar scaffold build)"

step "Done"
echo "Plug-in address (Tailz, normal): ${TAILZ[normal]}"
echo "IDs: $DEPLOY_JSON, $DEPLOYED_MD, scaffold.yml"
echo "Next: scripts/smoke_testnet.sh"
