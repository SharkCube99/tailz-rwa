# Deployed contracts (Stellar testnet)

Written by `scripts/deploy_testnet.sh` on 2026-12-15T17:45:32Z. Running the script
again deploys a fresh set and rewrites this file.
`scripts/smoke_testnet.sh` appends its results below.

> **Simulated data.** No testnet price feed covers USDY or USTRY, so both
> price sources below are mock contracts whose prices an admin sets.
> Test USDY, Test USTRY and Test USDC are demo tokens with no value, not
> affiliated with Ondo, Etherfuse or Circle.

**Plug-in address** (the Tailz feed a lending pool would use as its oracle,
`normal` scenario): [`CDBHCAG5MNVJ5DNFXCM5JOI5IJEJMQCZ43SHVX426ULFDHI3LDORCFVI`](https://stellar.expert/explorer/testnet/contract/CDBHCAG5MNVJ5DNFXCM5JOI5IJEJMQCZ43SHVX426ULFDHI3LDORCFVI)

Admin for all contracts: `GC2LEEAUCB3YG7D5XKLTFMXRJHID3BB7XBUAOECPS45PL45KYADNI333`

## Contracts

| Contract | What it is | ID |
|---|---|---|
| Tailz feed, `normal` | Official price on schedule; selling price 0.1% below it | [`CDBHCAG5MNVJ5DNFXCM5JOI5IJEJMQCZ43SHVX426ULFDHI3LDORCFVI`](https://stellar.expert/explorer/testnet/contract/CDBHCAG5MNVJ5DNFXCM5JOI5IJEJMQCZ43SHVX426ULFDHI3LDORCFVI) |
| Tailz feed, `thin` | Selling price 2% below official | [`CAL3H7QMKZKW4TEORXF6FUY6WVOL2VR7UGUMXJN3ITT6GENYUG7ITZNB`](https://stellar.expert/explorer/testnet/contract/CAL3H7QMKZKW4TEORXF6FUY6WVOL2VR7UGUMXJN3ITT6GENYUG7ITZNB) |
| Tailz feed, `crash` | Selling price 8% below official | [`CAZVXOSDXRJPIZS2VANFG3ZMR6ZAA7UXKGXH4XSQ7ODTC56DRSYOMBNJ`](https://stellar.expert/explorer/testnet/contract/CAZVXOSDXRJPIZS2VANFG3ZMR6ZAA7UXKGXH4XSQ7ODTC56DRSYOMBNJ) |
| Tailz feed, `missed` | Official price last published 10 days before deploy | [`CCZC7KP7FZHBNG26WGYAA7BMZWXWKVZB5UWXOBMO7URYIVC5QO76A3PE`](https://stellar.expert/explorer/testnet/contract/CCZC7KP7FZHBNG26WGYAA7BMZWXWKVZB5UWXOBMO7URYIVC5QO76A3PE) |
| Tailz feed, `jump` | Official price +3% vs the previous day | [`CDIQ6AAK3LHTYC2KTFLFMI6ONBY67MUAXXQEQBMCAZV2KE5FZY4WZNTD`](https://stellar.expert/explorer/testnet/contract/CDIQ6AAK3LHTYC2KTFLFMI6ONBY67MUAXXQEQBMCAZV2KE5FZY4WZNTD) |
| Tailz feed, `weekend` | Market treated as closed | [`CBUFV7SJEU2UMGEQBPQKBVG5PZANT7LGV6OROVVXG57NPLICQQDTY5FG`](https://stellar.expert/explorer/testnet/contract/CBUFV7SJEU2UMGEQBPQKBVG5PZANT7LGV6OROVVXG57NPLICQQDTY5FG) |
| Demo lending pool | Reads Tailz like Blend; 80% max loan-to-value | [`CBWNA6VMP2M45OEH5XLCVV2NBQFU52ESDBNPPNFNY7SNEFTBJW7L3ECS`](https://stellar.expert/explorer/testnet/contract/CBWNA6VMP2M45OEH5XLCVV2NBQFU52ESDBNPPNFNY7SNEFTBJW7L3ECS) |
| Test USDY | Demo token, faucet 1,000 a day | [`CDG3DQLUI3QHUYILP7657G7IWCHFQAJVAJ36URXVI72IXRWDRSMPAY4D`](https://stellar.expert/explorer/testnet/contract/CDG3DQLUI3QHUYILP7657G7IWCHFQAJVAJ36URXVI72IXRWDRSMPAY4D) |
| Test USTRY | Demo token, faucet 1,000 a day | [`CBUNKIPY3DXU5E6ST5UDSOZ46V43VLORINPFBIUEXZILJXRDYSIF7EO5`](https://stellar.expert/explorer/testnet/contract/CBUNKIPY3DXU5E6ST5UDSOZ46V43VLORINPFBIUEXZILJXRDYSIF7EO5) |
| Test USDC | Demo token, lent by the pool | [`CCZNPHNJNSEUBLUIIYZ7W4KKLFOD4PHVQOPOG7GC5WRG2HX6WLRRQC6O`](https://stellar.expert/explorer/testnet/contract/CCZNPHNJNSEUBLUIIYZ7W4KKLFOD4PHVQOPOG7GC5WRG2HX6WLRRQC6O) |
| Official price source | SIMULATED, 14 decimals | [`CBL2LR7SB2VBO62ICRNHK4QO3BPAQ6MAJVBFVAUA2KOWVDVVSZQTFCT7`](https://stellar.expert/explorer/testnet/contract/CBL2LR7SB2VBO62ICRNHK4QO3BPAQ6MAJVBFVAUA2KOWVDVVSZQTFCT7) |
| Selling price source | SIMULATED, 7 decimals | [`CDXJTN4SXLUF6KBMSX3VFHMUBAYERBP6M5OHNWEVR4BXJFM4QC3AVHIQ`](https://stellar.expert/explorer/testnet/contract/CDXJTN4SXLUF6KBMSX3VFHMUBAYERBP6M5OHNWEVR4BXJFM4QC3AVHIQ) |

## Simulated prices at deploy time

Official prices: Test USDY 1.12, Test USTRY 1.05 (`jump`: 3% higher).
In every scenario except `missed`, the sources stay current on their own.

Tailz settings for both funds: official price due 21:00 UTC on business days with a
4-hour grace period; growth up to 6% a year plus 0.5% tolerance; block when the
selling price is 5% or more below official; 0.25% discount while the market is
closed; selling price at most 15 minutes old. Holidays: 2026-12-25, 2027-01-01,
2027-01-18, 2027-02-15.

Contracts stay alive for 60 days after their last on-chain use. If the demo
sits idle longer than that, run the deploy script again.

## Smoke test, 2026-12-15T17:49:15Z

Run by `scripts/smoke_testnet.sh` as `GC2LEEAUCB3YG7D5XKLTFMXRJHID3BB7XBUAOECPS45PL45KYADNI333`. All checks passed.
Prices are SIMULATED (see the note at the top).

### Every scenario (read-only checks, nothing sent)

| Scenario | Fund | Result | Safe price (USD) | Can borrow against 1,000 tokens | Detail |
|---|---|---|---|---|---|
| `normal` | Test USDY | Price reported | 1.1188 | 895.10 Test USDC | selling price 0.10% below official |
| `normal` | Test USTRY | Price reported | 1.0489 | 839.16 Test USDC | selling price 0.10% below official |
| `thin` | Test USDY | Price reported | 1.0976 | 878.08 Test USDC | selling price 2.00% below official |
| `thin` | Test USTRY | Price reported | 1.0290 | 823.20 Test USDC | selling price 2.00% below official |
| `crash` | Test USDY | Blocked: selling price far below official price | none | 0 | Tailz error #8 (PriceGap) |
| `crash` | Test USTRY | Blocked: selling price far below official price | none | 0 | Tailz error #8 (PriceGap) |
| `missed` | Test USDY | Blocked: today's official price is missing | none | 0 | Tailz error #4 (MissedPublish) |
| `missed` | Test USTRY | Blocked: today's official price is missing | none | 0 | Tailz error #4 (MissedPublish) |
| `jump` | Test USDY | Blocked: price moved too fast for this fund | none | 0 | Tailz error #6 (ImpossibleMove) |
| `jump` | Test USTRY | Blocked: price moved too fast for this fund | none | 0 | Tailz error #6 (ImpossibleMove) |
| `weekend` | Test USDY | Price reported | 1.1160 | 892.86 Test USDC | selling price 0.10% below official; market closed, 0.25% discount |
| `weekend` | Test USTRY | Price reported | 1.0463 | 837.06 Test USDC | selling price 0.10% below official; market closed, 0.25% discount |

### Transactions on Stellar

| Scenario | What happened | Transaction |
|---|---|---|
| Faucet | Claimed 1,000 Test USDY | [`1b13ed3732b7...`](https://stellar.expert/explorer/testnet/tx/1b13ed3732b79bcbc05a8e58a08989d20553bedae379a85f9a2fb3af59d7ca31) |
| `normal` | Borrowed 50 Test USDC against 100 Test USDY at 1.1188 | [`e8085db4896c...`](https://stellar.expert/explorer/testnet/tx/e8085db4896cb0dc302e8bf78be1e108e7f318848fe36f2c2c26d45e78e152af) |
| `crash` | Blocked: selling price far below official price (reason 8); nothing moved | [`6463faea1bd7...`](https://stellar.expert/explorer/testnet/tx/6463faea1bd71a048ef53caf4b99c2cdc77676330db21e27e7ad32c4515e4fbf) |
| `missed` | Blocked: today's official price is missing (reason 4); nothing moved | [`de1ec2177244...`](https://stellar.expert/explorer/testnet/tx/de1ec21772444d2da9f85cc709a102cbf2aa5027b2a48553910e841bc6cb1ccb) |
| `jump` | Blocked: price moved too fast for this fund (reason 6); nothing moved | [`ce2bf92a67e3...`](https://stellar.expert/explorer/testnet/tx/ce2bf92a67e3d0da3384f247119d04bce0fc8b9a56a962824b63e9b1b2f6f323) |
