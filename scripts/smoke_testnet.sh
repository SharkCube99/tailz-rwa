#!/usr/bin/env bash
# Runs every Tailz demo scenario on testnet through the CLI and appends the
# results to DEPLOYED_CONTRACTS.md:
#   - read-only checks (nothing sent) of all 6 scenarios x 2 funds
#   - real transactions: 1 successful borrow, plus blocked borrows for
#     `crash`, `missed` and `jump` (each recorded on Stellar, nothing moved)
# Every result is compared with what its scenario should produce; any
# mismatch is reported and makes the script exit with status 1.
#
# Usage (Git Bash):  scripts/smoke_testnet.sh   (after scripts/deploy_testnet.sh)
# Env:   TAILZ_SOURCE  stellar identity that borrows and pays fees (default: dev)
set -euo pipefail
source "$(dirname "$0")/lib/common.sh"

LOG=target/smoke_testnet.log
mkdir -p target
: >"$LOG"
trap 'echo "Smoke test failed near line $LINENO. Full CLI output: $LOG" >&2' ERR

QUOTE=10000000000     # limits are quoted for 1,000 tokens (7 decimals)
COLLATERAL=1000000000 # each real borrow locks 100 Test USDY
BORROW=500000000      # ... and borrows 50 Test USDC

declare -A EXPECT_REASON=([normal]=0 [thin]=0 [crash]=8 [missed]=4 [jump]=6 [weekend]=0)

reason_name() {
  case $1 in
  0) echo "none" ;;
  1) echo "NotListed" ;;
  2) echo "MissingPrice" ;;
  3) echo "BadDecimals" ;;
  4) echo "MissedPublish" ;;
  5) echo "BadTimestamp" ;;
  6) echo "ImpossibleMove" ;;
  7) echo "SellingPriceStale" ;;
  8) echo "PriceGap" ;;
  9) echo "InvalidConfig" ;;
  10) echo "OverLimit" ;;
  *) echo "Unexplained" ;;
  esac
}

reason_text() {
  case $1 in
  4) echo "today's official price is missing" ;;
  6) echo "price moved too fast for this fund" ;;
  7) echo "selling price is outdated" ;;
  8) echo "selling price far below official price" ;;
  10) echo "over the borrow limit" ;;
  *) echo "$(reason_name "$1")" ;;
  esac
}

MISMATCHES=()
mismatch() {
  echo "  MISMATCH: $*"
  MISMATCHES+=("$*")
}

step "Loading the deployment"
need stellar
need node
LENDER=$(deployed lender)
is_contract_id "$LENDER" || fail "no lender ID in $DEPLOY_JSON"
USDY=$(deployed tokens.USDY)
BORROWER=$(cli keys address "$SOURCE") || fail "no stellar identity named '$SOURCE'"
echo "Deployed $(deployed deployedAt); lending pool $LENDER; borrower $BORROWER"

# ----- 1. every scenario, read-only -----

step "Checking all scenarios (read-only, nothing sent)"
ROWS=()
for s in "${SCENARIOS[@]}"; do
  tailz=$(deployed "tailz.$s")
  for fund in "${FUNDS[@]}"; do
    token=$(deployed "tokens.$fund")
    limit=$(view "$LENDER" borrow_limit --scenario "$s" --fund "$fund" --collateral_amount "$QUOTE") ||
      fail "borrow_limit failed for $s/$fund"
    reason=$(json_get "$limit" reason_code)
    [ "$reason" = "${EXPECT_REASON[$s]}" ] ||
      mismatch "$s/$fund: expected reason ${EXPECT_REASON[$s]}, got $reason"

    if [ "$reason" = 0 ]; then
      check=$(view "$tailz" check --asset "{\"Stellar\":\"$token\"}") || fail "check failed for $s/$fund"
      safe=$(json_get "$check" safe_price)
      official=$(json_get "$check" official_price)
      selling=$(json_get "$check" selling_price)
      gap=$(json_get "$check" gap_bps)
      discount=$(json_get "$check" closed_discount_bps)
      open=$(json_get "$check" market_open)
      max=$(json_get "$limit" max_usdc)
      # The lower of the two prices, less any closed-market discount.
      lower=$((selling < official ? selling : official))
      expected_safe=$((lower * (10000 - discount) / 10000))
      [ "$safe" = "$expected_safe" ] || mismatch "$s/$fund: safe price $safe, expected $expected_safe"
      [ "$(json_get "$limit" safe_price)" = "$safe" ] || mismatch "$s/$fund: pool and Tailz disagree on the price"
      case $s in
      normal) [ "$gap" = 10 ] || mismatch "normal/$fund: gap $gap bp, expected 10" ;;
      thin) [ "$gap" = 200 ] || mismatch "thin/$fund: gap $gap bp, expected 200" ;;
      weekend)
        [ "$discount" = 25 ] || mismatch "weekend/$fund: discount $discount bp, expected 25"
        [ "$open" = false ] || mismatch "weekend/$fund: market should be closed"
        ;;
      esac
      result="Price reported"
      detail="selling price $(fmt_units "$gap" 2 2)% below official"
      if [ "$discount" != 0 ]; then detail="$detail; market closed, $(fmt_units "$discount" 2 2)% discount"; fi
      price_cell=$(fmt_units "$safe" 14 4)
      limit_cell="$(fmt_units "$max" 7 2) Test USDC"
    else
      result="Blocked: $(reason_text "$reason")"
      detail="Tailz error #$reason ($(reason_name "$reason"))"
      price_cell="none"
      limit_cell="0"
    fi
    echo "  $s / Test $fund: $result ($detail)"
    ROWS+=("| \`$s\` | Test $fund | $result | $price_cell | $limit_cell | $detail |")
  done
done

# ----- 2. collateral for the real borrows -----

step "Getting Test USDY for the borrower"
FAUCET_ROW=""
next=$(view "$USDY" next_claim --to "$BORROWER") || fail "next_claim failed"
if ((next <= $(date +%s))); then
  send "$USDY" faucet --to "$BORROWER" || fail "faucet failed"
  echo "  Claimed 1,000 Test USDY (tx $SENT_TX)"
  FAUCET_ROW="| Faucet | Claimed 1,000 Test USDY | [\`${SENT_TX:0:12}...\`]($EXPLORER/tx/$SENT_TX) |"
else
  echo "  Already claimed in the last 24h; using the existing balance"
fi
balance=$(view "$USDY" balance --account "$BORROWER" | tr -d '"') || fail "balance failed"
((balance >= COLLATERAL)) ||
  fail "the borrower holds $(fmt_units "$balance" 7 2) Test USDY, needs 100; try again after the faucet resets"

# ----- 3. real transactions -----

step "Sending borrows: 100 Test USDY collateral, 50 Test USDC each"
TX_ROWS=()
for s in normal crash missed jump; do
  send "$LENDER" borrow --user "$BORROWER" --scenario "$s" --fund USDY \
    --collateral_amount "$COLLATERAL" --usdc_amount "$BORROW" || fail "borrow failed for $s"
  [ -n "$SENT_TX" ] || fail "no transaction hash for the $s borrow"
  borrowed=$(json_get "$SENT_RESULT" Borrowed)
  blocked=$(json_get "$SENT_RESULT" Blocked)
  if [ "$s" = normal ]; then
    [ -n "$borrowed" ] || mismatch "normal: expected a borrow, got $SENT_RESULT"
    what="Borrowed 50 Test USDC against 100 Test USDY at $(fmt_units "${borrowed:-0}" 14 4)"
  else
    [ "$blocked" = "${EXPECT_REASON[$s]}" ] ||
      mismatch "$s: expected Blocked(${EXPECT_REASON[$s]}), got $SENT_RESULT"
    what="Blocked: $(reason_text "${blocked:-0}") (reason $blocked); nothing moved"
  fi
  echo "  $s: $what (tx $SENT_TX)"
  TX_ROWS+=("| \`$s\` | $what | [\`${SENT_TX:0:12}...\`]($EXPLORER/tx/$SENT_TX) |")
done

# ----- 4. record -----

step "Appending results to $DEPLOYED_MD"
if ((${#MISMATCHES[@]} == 0)); then
  verdict="All checks passed."
else
  verdict="**${#MISMATCHES[@]} mismatch(es):** $(printf '%s; ' "${MISMATCHES[@]}")"
fi
{
  cat <<EOF

## Smoke test, $(date -u +%Y-%m-%dT%H:%M:%SZ)

Run by \`scripts/smoke_testnet.sh\` as \`$BORROWER\`. $verdict
Prices are SIMULATED (see the note at the top).

### Every scenario (read-only checks, nothing sent)

| Scenario | Fund | Result | Safe price (USD) | Can borrow against 1,000 tokens | Detail |
|---|---|---|---|---|---|
EOF
  printf '%s\n' "${ROWS[@]}"
  cat <<EOF

### Transactions on Stellar

| Scenario | What happened | Transaction |
|---|---|---|
EOF
  if [ -n "$FAUCET_ROW" ]; then echo "$FAUCET_ROW"; fi
  printf '%s\n' "${TX_ROWS[@]}"
} >>"$DEPLOYED_MD"

if ((${#MISMATCHES[@]} > 0)); then
  echo "Smoke test found ${#MISMATCHES[@]} mismatch(es); see $DEPLOYED_MD" >&2
  exit 1
fi
step "Done: every scenario behaved as expected"
