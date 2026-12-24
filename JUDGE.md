# Judge path — 2 minutes, no trust required

Contract (Stellar testnet):
`CAFGV7K6NDR5LBMRK7KWFEWNO2UDX7HNJ5XUGJ33WZWSA4XTNUT4LYEK`
Explorer: https://stellar.expert/explorer/testnet/contract/CAFGV7K6NDR5LBMRK7KWFEWNO2UDX7HNJ5XUGJ33WZWSA4XTNUT4LYEK

## 1. Read a receipt (free, no wallet install for the read path)

```sh
stellar contract invoke \
  --id CAFGV7K6NDR5LBMRK7KWFEWNO2UDX7HNJ5XUGJ33WZWSA4XTNUT4LYEK \
  --network testnet --source-account <any-funded-testnet-identity> \
  -- get_receipt --id 0 --milestone 1
```

Expected: score_bps 5000, paid_to_freelancer 2500000, refunded_to_client
2500000, rating 4, reputation_points 58.

## 2. Recompute the score by hand

Milestone 2 (awaiting countersign): rows 800/1000, checks 40/50,
reconciled 0.4/0.5.
4000×0.8 + 4000×0.8 + 2000×0.8 = 3200+3200+1600 = **8000** = stored score.
Or call `compute_score --rows_checked 800 --min_rows 1000 --checks_passed 40
--checks_total 50 --reconciled_total 4000000 --target_reconciled 5000000`.

## 3. Check the money

Release tx `ac58e440970b886e032f58b2b7f760c46591e5d1abddbc692a846f95eb8806e5`
shows two transfers in one transaction: 0.25 to the freelancer, 0.25 refunded
to the client — proportional pay, atomically. Full seed table in README.

## 4. Run the tests

```sh
cargo test -p proof-escrow   # 28 tests, failure paths included
```

## 5. Agent-payable verification

`verify_receipt --id 0 --milestone 0 --payer <you> --fee 100000` pays 0.01 to
the freelancer and returns the full receipt. Seed tx:
`98d11ff891ae9e734428fef73872ef7d86b421859a5a3eec8769d53de20b7fb9`.
