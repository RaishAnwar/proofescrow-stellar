# ProofEscrow — money moves against numbers, not vibes

**Quantitative proof-of-work receipts gating proportional stablecoin milestone
release on Stellar.** Built for Stellar Hacks: Full Orbit (Dec 2026).

A cross-border freelancer and a foreign client do not trust each other, and
"delivered, please pay" is not verifiable. Plain escrow only moves the argument:
the client still decides by feel whether work was good, and the freelancer has
no portable proof for the next client.

ProofEscrow makes the **receipt** the product. The freelancer submits a
proof receipt carrying measurable QA metrics — rows checked, faults found,
checks passed/total, reconciled total, artifact hash. The contract scores it
deterministically in basis points, the client countersigns (or disputes inside
the window), and release pays `milestone × score / 10,000` to the freelancer
and refunds the remainder to the client in the same transaction. Silence past
the dispute window auto-releases at the same proportional amount but earns
reduced reputation. Any agent can pay a capped micro-fee to verify a receipt
on-chain; reputation becomes a paid API, not a badge image.

## Live on Stellar testnet (verify, don't trust)

| Item | Value |
|---|---|
| Contract | [`CAFGV7K6NDR5LBMRK7KWFEWNO2UDX7HNJ5XUGJ33WZWSA4XTNUT4LYEK`](https://stellar.expert/explorer/testnet/contract/CAFGV7K6NDR5LBMRK7KWFEWNO2UDX7HNJ5XUGJ33WZWSA4XTNUT4LYEK) |
| Wasm upload tx | `edd2e677d64995b15aec81ce9e9c88c731dc10d77bfe5c4b7ab33ad10eeb4c2c` |
| Deploy tx | `0f12afa0d5a370630b7b09a682c8e31211d97bad3f6420c8ce9d0c72c57c5ade` |
| Wasm hash | `36df8f49d20555867fca8b5a720bf6dbcd78ef06399a98165f679e959cc81adc` |
| Demo agreement | id `0`, milestones 1 / 0.5 / 0.25 (native XLM SAC `CDLZFC3SYJYDZT7K67VZ75HPJVIEUVNIXF47ZG2FB2RMQQVU2HHGCYSC`; contract is token-agnostic, USDC SAC run in progress) |
| Demo client / freelancer | `GDWN63U3C6C3SS3HHI7SP63AV7JDFG2SNCG7VKTQTGRMX6GDVQU3OMMH` / `GDQVKVEW7KIHFGVLE6PHDCPPN3TMFNFIGKJ3FRPDINNPPJGKW6OALIET` |

Seeded demo state, every step a real testnet transaction:

| Step | Result | Tx |
|---|---|---|
| create_agreement (3 milestones, min_rows 1000, target 0.5) | id 0 | `4d8756ae03c948e553c658d52513d65ea59cbdfb5d44925b8e9f600f5e175e01` |
| fund 1.75 | escrowed | `5a363f472e602d89059759aea2b518c1bb09c98bea3b4547fd54c7865cb4ee83` |
| proof m0: 1000 rows, 12 faults, 50/50 checks | **score 10000** | `2ad7eecff089ba2cfa79a59ed60c52a3cd54493f063134ba858931ac470ae261` |
| countersign m0 rating 5, release | paid **1.0**, refund 0 | `e9cf696e4c6a10f90858fca261eb60b0fdfbc5c3909bdfcdf5dceb55649391f4` |
| proof m1: 500 rows, 25/50 checks, half reconciled | **score 5000** | `ca4d6bc8c24c7486137d308b1bab02fc904f941b90b290389e26641259477152` |
| countersign m1 rating 4, release | paid **0.25**, refunded **0.25** | `ac58e440970b886e032f58b2b7f760c46591e5d1abddbc692a846f95eb8806e5` |
| proof m2: 800 rows, 40/50 checks | **score 8000**, awaiting countersign | `90f9ee3f7443b435d21847a864681139750d7fc6395af656c3324d121661e2fc` |
| agent `verify_receipt` m0, fee 0.01 | receipt returned, fee to freelancer | `98d11ff891ae9e734428fef73872ef7d86b421859a5a3eec8769d53de20b7fb9` |

Freelancer reputation after the seed: **58 points** (35 + 23, formula below),
2 released, 1 unique client, 1.25 earned. Recompute it by hand — that is the
point.

## The score (published, hand-recomputable)

```
completeness   = 4000 × min(rows_checked, min_rows) / min_rows
quality        = 4000 × checks_passed / checks_total
reconciliation = 2000 × min(reconciled_total, target) / target
score_bps      = completeness + quality + reconciliation   (0..10,000)
paid           = milestone_amount × score_bps / 10,000
refund         = milestone_amount − paid        (same transaction)
```

`compute_score` is a public contract function: any judge or agent can
recompute a receipt's score and compare with the stored value. Example from
the seed, milestone 2: 4000×800/1000 + 4000×40/50 + 2000×0.4/0.5
= 3200 + 3200 + 1600 = **8000**. ✓ matches on-chain.

## Reputation (capped, anti-farming)

Per released milestone: countersigned `10 + rating×2 + score_bps/1000`
(max 30) plus `+5` the first time a given client pays this freelancer;
auto-release (client silence) `4 + score_bps/2000` (max 9, no unique-client
bonus). Disputes are counted permanently. Farming the same client cannot
inflate the unique-client component.

## Why this is not plain escrow

Milestone escrow on Stellar already exists (Trustless Work and others), and
confidential-deliverable escrow and hash-anchored agent receipts appeared in
this hackathon's field. None of them condition payment on a **quantitative,
machine-checkable work score** or pay **proportionally** to that score with
the remainder refunded atomically. ProofEscrow is complementary to escrow
rails: the settlement is boring on purpose, the receipt protocol is the
product — and `verify_receipt` lets an agent buy that verification per call,
which is where agent payments (x402/MPP) meet human freelance work.

## Contract surface

`create_agreement · fund · cancel (pre-funding only) · submit_proof ·
countersign · dispute · release · claim_expired · resolve (arbiter) ·
verify_receipt (agent-payable, fee capped at 0.1 token) · get_agreement ·
get_milestone · get_receipt · reputation · compute_score · agreement_count`

Guards: client ≠ freelancer (self-approval impossible), arbiter distinct from
both, 1–10 milestones, positive amounts, dispute window 60s–30d, metrics
validated (faults ≤ rows, passed ≤ total), release exactly once, dispute only
inside the window, every transition emits an event, persistent storage with
TTL extension. Token-agnostic via the SEP-41 token interface (XLM SAC in the
seed; Circle testnet USDC SAC `CBIELTK6YBZJU5UP2WWQEUCYKLPU6AUNZ2BQ4WWFEIE3USCIHMXQDAMA`
is the production target asset).

## Run it

```sh
# tests: 28, including failure paths (double release, self-approval,
# wrong-party countersign, dispute after window, claim before window…)
cargo test -p proof-escrow

# build
stellar contract build --package proof-escrow

# read the seeded receipt (any funded testnet identity)
stellar contract invoke --id CAFGV7K6NDR5LBMRK7KWFEWNO2UDX7HNJ5XUGJ33WZWSA4XTNUT4LYEK \
  --network testnet --source-account <your-testnet-identity> \
  -- get_receipt --id 0 --milestone 1
```

See `JUDGE.md` for the 2-minute verification path and `SECURITY.md` for the
threat model and honest limits.

## Status (honest)

Working: contract v1 deployed and seeded end-to-end on testnet (above),
28/28 unit tests. In progress: Circle testnet USDC end-to-end run, static
demo page reading contract state, one-command judge script, demo video.
Not claimed: mainnet deployment, audit, real users, x402 HTTP wrapper
(`verify_receipt` is the on-chain paid-verification primitive it would wrap).
Testnet only; unaudited; do not send mainnet funds.
