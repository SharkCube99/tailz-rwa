# Shared helpers for the Tailz testnet scripts. Source it; don't run it.
# Run the scripts from Git Bash on Windows (see CLAUDE.md).
#
# Never prints or logs secret keys: the CLI signs with a named identity
# (TAILZ_SOURCE, default `dev`), and only public addresses are written out.

cd "$(dirname "${BASH_SOURCE[0]}")/../.."
ROOT=$(pwd)

# Windows installs (rustup, Stellar CLI) aren't always on Git Bash's PATH.
if ! command -v stellar >/dev/null 2>&1; then
  export PATH="$HOME/.cargo/bin:/c/Program Files (x86)/Stellar CLI:$PATH"
fi

# Pass arguments (JSON, contract IDs) to native programs unchanged; Git Bash
# otherwise rewrites anything that looks like a Unix path.
export MSYS_NO_PATHCONV=1

NETWORK=testnet
SOURCE=${TAILZ_SOURCE:-dev}
WASM_DIR=target/wasm32v1-none/release
DEPLOY_JSON=app/src/deployments/testnet.json
DEPLOYED_MD=DEPLOYED_CONTRACTS.md
EXPLORER=https://stellar.expert/explorer/testnet

SCENARIOS=(normal thin crash missed jump weekend)
FUNDS=(USDY USTRY)

step() { printf '\n==> %s\n' "$*"; }
fail() {
  echo "ERROR: $*" >&2
  echo "Full CLI output: $LOG" >&2
  exit 1
}

need() { command -v "$1" >/dev/null 2>&1 || fail "$1 not found on PATH"; }

# Run the stellar CLI. Its progress output (stderr) goes to the log file;
# stdout (the result) is returned without Windows line endings.
cli() {
  echo "\$ stellar $*" >>"$LOG"
  stellar "$@" 2>>"$LOG" | tr -d '\r'
}

# A read-only call: simulated, never sent.
view() {
  local id=$1
  shift
  cli contract invoke --id "$id" --source "$SOURCE" --network "$NETWORK" --send=no -- "$@"
}

# A call that is always sent as a transaction. Sets SENT_RESULT and SENT_TX.
send() {
  local id=$1 err
  shift
  err=$(mktemp)
  echo "\$ stellar contract invoke --id $id -- $*" >>"$LOG"
  if ! SENT_RESULT=$(stellar contract invoke --id "$id" --source "$SOURCE" --network "$NETWORK" \
    --send=yes -- "$@" 2>"$err" | tr -d '\r'); then
    cat "$err" >>"$LOG"
    rm -f "$err"
    return 1
  fi
  cat "$err" >>"$LOG"
  SENT_TX=$(grep -oE 'tx/[0-9a-f]{64}' "$err" | tail -1 | cut -d/ -f2 || true)
  rm -f "$err"
}

is_contract_id() { [[ $1 =~ ^C[A-Z2-7]{55}$ ]]; }

# Read a value from a JSON string by dotted path ("" if missing).
json_get() {
  node -e '
    let v = JSON.parse(process.argv[1]);
    for (const k of process.argv[2].split(".")) v = v == null ? undefined : v[k];
    if (v === undefined || v === null) v = "";
    console.log(typeof v === "object" ? JSON.stringify(v) : String(v));
  ' -- "$1" "$2"
}

# Read a value from the deployment file by dotted path.
deployed() {
  [ -f "$DEPLOY_JSON" ] || fail "$DEPLOY_JSON not found: run scripts/deploy_testnet.sh first"
  json_get "$(cat "$DEPLOY_JSON")" "$1"
}

# Integer with N decimals -> human number with D shown decimals (rounded down).
fmt_units() {
  node -e '
    const [v, n, d] = [BigInt(process.argv[1]), Number(process.argv[2]), Number(process.argv[3])];
    const neg = v < 0n, a = neg ? -v : v, s = 10n ** BigInt(n);
    const frac = ((a % s) * 10n ** BigInt(d) / s).toString().padStart(d, "0");
    console.log((neg ? "-" : "") + (a / s).toString() + (d ? "." + frac : ""));
  ' -- "$1" "$2" "$3"
}
