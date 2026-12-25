# Judge path — 2 minutes, no trust required

Contract v2 (Stellar testnet, seeded in Circle testnet USDC):
`CAYOQ7KSFV7AFO4GNX5LPETUJ7I53EN7D76YNVYCIF6NL2NFDDOJKISA`
Explorer: https://stellar.expert/explorer/testnet/contract/CAYOQ7KSFV7AFO4GNX5LPETUJ7I53EN7D76YNVYCIF6NL2NFDDOJKISA

Fastest path: `./scripts/judge.sh <your-testnet-identity>` — it runs steps
1, 2 and the reputation read below. No identity yet? Create and fund one
free (testnet only):

```sh
stellar keys generate judge --network testnet
curl "https://friendbot.stellar.org/?addr=$(stellar keys public-key judge)"
```

## 1. Read a receipt (free read path)

```sh
stellar contract invoke \
  --id CAYOQ7KSFV7AFO4GNX5LPETUJ7I53EN7D76YNVYCIF6NL2NFDDOJKISA \
  --network testnet --source-account <any-funded-testnet-identity> \
  -- get_receipt --id 0 --milestone 1
```

Expected: score_bps 5100, paid_to_freelancer 5100000 (0.51 USDC),
refunded_to_client 4900000 (0.49 USDC), rating 4, reputation_points 58.

## 2. Recompute the score by hand

Milestone 2 (awaiting countersign, 7-day window from 25 Dec): rows 800/1000,
faults 7, checks 40/50, reconciled 0.4/0.5.
3500×0.8 + 3500×0.8 + 1000×7/8 + 2000×0.8
= 2800 + 2800 + 875 + 1600 = **8075** = stored score.
Or call `compute_score --rows_checked 800 --min_rows 1000 --faults_found 7
--checks_passed 40 --checks_total 50 --reconciled_total 4000000
--target_reconciled 5000000`.

## 3. Check the money

Release tx `a495ff089bde14ce6c7c1bcce2f22b889061f5fb2af014d0718c86c77ae45ea4`
shows two USDC transfers in one transaction: 0.51 to the freelancer, 0.49
refunded to the client — proportional pay, atomically. Balances reconcile:
client 6.99, freelancer 2.52, agent 0.99 USDC. Full seed table in README.

## 4. Run the tests

```sh
cargo test -p proof-escrow   # 31 tests, failure paths included
```

## 5. Agent-payable verification

`verify_receipt --id 0 --milestone 0 --payer <you> --fee 100000` pays
0.01 USDC to the freelancer and returns the full receipt (your account needs
a USDC trustline and balance). Seed tx:
`7b31238078070b97697d597955501d172c13520a0c43525981dbf3ed6c670d9c`.
