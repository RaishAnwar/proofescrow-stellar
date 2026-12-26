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

Contract v2, seeded end-to-end in **Circle testnet USDC**
(issuer `GBBD47IF6LWK7P7MDEVSCWR7DPUWV3NY3DTQEVFL4NAT4AQH3ZLLFLA5`,
SAC `CBIELTK6YBZJU5UP2WWQEUCYKLPU6AUNZ2BQ4WWFEIE3USCIHMXQDAMA`):

| Item | Value |
|---|---|
| Contract | [`CAYOQ7KSFV7AFO4GNX5LPETUJ7I53EN7D76YNVYCIF6NL2NFDDOJKISA`](https://stellar.expert/explorer/testnet/contract/CAYOQ7KSFV7AFO4GNX5LPETUJ7I53EN7D76YNVYCIF6NL2NFDDOJKISA) |
| Deploy tx | `6c3f269a3cb1f13f109f0a599bb20a4e954d969e8dc6078d45f77575a997700b` |
| Wasm hash | `b5bf7083e9dbc5e902ddd5c30c6a615d8f943fb2dfbbed36669d963022afbf38` |
| Demo agreement | id `0`, milestones 2 / 1 / 0.5 USDC, min_rows 1000, reconciliation target 0.5, 7-day dispute window |
| Demo client / freelancer | `GDWN63U3C6C3SS3HHI7SP63AV7JDFG2SNCG7VKTQTGRMX6GDVQU3OMMH` / `GDQVKVEW7KIHFGVLE6PHDCPPN3TMFNFIGKJ3FRPDINNPPJGKW6OALIET` |

Seeded demo state, every step a real testnet transaction in USDC:

| Step | Result | Tx |
|---|---|---|
| create_agreement (3 milestones, total 3.5 USDC) | id 0 | `c0c7ad059b7757274e3adc505055893aed3fbfc50f0b313194fded9c12c0221f` |
| fund 3.5 USDC | escrowed | `85880df6d592b992a2c3b7bf597a3248111e00c199a7258e1df0fd60bee21a74` |
| proof m0: 1000 rows, 12 faults, 50/50 checks, 0.5 reconciled | **score 10000** | `0512d5be9ea07b65ef47566ee183ea4dbdefee9bd579446d5b3c33093dc1beb3` |
| countersign m0 rating 5, release | paid **2.0 USDC**, refund 0 | `48130e35e387637319d13690b87c75fc620434e425cf33c9bad0a4c95b3711cb` |
| proof m1: 500 rows, 3 faults, 25/50 checks, 0.25 reconciled | **score 5100** | `31e36c07784356b1d64bba281cdbf5f3edff722981d8bc1d4741d09f68753344` |
| countersign m1 rating 4, release | paid **0.51 USDC**, refunded **0.49 USDC**, same tx | `a495ff089bde14ce6c7c1bcce2f22b889061f5fb2af014d0718c86c77ae45ea4` |
| proof m2: 800 rows, 7 faults, 40/50 checks, 0.4 reconciled | **score 8075**, awaiting countersign | `8a2d2abebed7b7f2515893eba797e6a0a14526f9ab229208980d532c454ae461` |
| agent `verify_receipt` m0, fee 0.01 USDC | receipt returned, fee to freelancer | `7b31238078070b97697d597955501d172c13520a0c43525981dbf3ed6c670d9c` |

Balances reconcile exactly: client 10 → 6.99 USDC (3.5 escrowed, 0.49
refunded), freelancer 0 → 2.52 USDC (2.0 + 0.51 + 0.01 verify fee),
agent 1 → 0.99 USDC. Freelancer reputation after the seed: **58 points**
(35 + 23, formula below), 2 released, 1 unique client, 2.51 USDC earned.
Recompute it by hand — that is the point.

An earlier v1 deployment (`CAFGV7K6...LYEK`, native XLM seed) is superseded
by v2 above, which adds the countersign window check, reduced
dispute-win reputation, and faults in the score formula.

## The score (published, hand-recomputable)

```
completeness    = 3500 × min(rows_checked, min_rows) / min_rows
quality         = 3500 × checks_passed / checks_total
fault_reporting = 1000 × min(faults_found, rows_checked/100)
                  / max(1, rows_checked/100)
                  (full component at faults >= 1% of rows checked;
                  capped so invented faults gain at most 10%)
reconciliation  = 2000 × min(reconciled_total, target) / target
                  (2000 if target == 0: client set no target, waived)
score_bps       = completeness + quality + fault_reporting
                  + reconciliation   (0..10,000)
paid            = milestone_amount × score_bps / 10,000
refund          = milestone_amount − paid        (same transaction)
```

`compute_score` is a public contract function: any judge or agent can
recompute a receipt's score and compare with the stored value. Example from
the seed, milestone 2: 3500×800/1000 + 3500×40/50 + 1000×7/8 + 2000×0.4/0.5
= 2800 + 2800 + 875 + 1600 = **8075**. ✓ matches on-chain.

## Reputation (capped, anti-farming)

Per released milestone: countersigned `10 + rating×2 + score_bps/1000`
(max 30) plus `+5` the first time a given client pays this freelancer;
auto-release (client silence) `4 + score_bps/2000` (max 9, no unique-client
bonus); dispute won at the arbiter `2 + score_bps/2000` (max 7, no bonus —
a disputed win never earns countersigned weight). Disputes are counted
permanently. Farming the same client cannot inflate the unique-client
component.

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
validated (faults ≤ rows, passed ≤ total), release exactly once, countersign
and dispute only inside the window, auto-release only after it, every
transition emits an event, persistent storage with TTL extension.
Token-agnostic via the SEP-41 token interface; seeded and proven with Circle
testnet USDC (above).

## Run it

```sh
# tests: 31, including failure paths (double release, self-approval,
# countersign after window, dispute-win reputation, faults in score…)
cargo test -p proof-escrow

# build
stellar contract build --package proof-escrow

# read the seeded receipt (any funded testnet identity)
stellar contract invoke --id CAYOQ7KSFV7AFO4GNX5LPETUJ7I53EN7D76YNVYCIF6NL2NFDDOJKISA \
  --network testnet --source-account <your-testnet-identity> \
  -- get_receipt --id 0 --milestone 1
```

See `JUDGE.md` for the 2-minute verification path and `SECURITY.md` for the
threat model and honest limits.

## Status (honest)

Working: contract v2 deployed and seeded end-to-end in Circle testnet USDC
(above), 31/31 unit tests, fmt/clippy clean,
one-command judge script (`scripts/judge.sh`), static demo page
(`demo/`, hosted at https://raishanwar.github.io/proofescrow-stellar/demo/).
Demo video: https://www.youtube.com/watch?v=Y4YrnHftUjE
Not claimed: mainnet deployment, audit, real users, x402 HTTP wrapper
(`verify_receipt` is the on-chain paid-verification primitive it would wrap).
Testnet only; unaudited; do not send mainnet funds.
