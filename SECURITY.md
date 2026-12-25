# Security model & honest limits

Unaudited, testnet only. Do not send mainnet funds.

## Trust assumptions
- The contract cannot judge work quality itself. It enforces arithmetic:
  metrics are freelancer-reported, the client countersigns or disputes inside
  the window, and payment is proportional to the reported-and-countersigned
  score. A client who countersigns false metrics has accepted them.
- The arbiter is a named third party chosen at agreement creation (enforced
  distinct from client and freelancer). A colluding arbiter can decide a
  disputed milestone wrongly; choose arbiters accordingly.
- Artifact content stays off-chain; only its SHA-256 hash is anchored. The
  client must check the artifact matches the hash before countersigning.

## Enforced on-chain
- client ≠ freelancer (self-approval impossible); arbiter ≠ both parties.
- Every mutating call requires auth of the named role and rejects other
  callers with `Unauthorized`.
- Release exactly once (status machine); countersign and dispute only
  inside the window (a late countersign cannot pre-empt auto-release);
  auto-release only after it; disputed funds frozen until resolution.
  A dispute won at the arbiter earns reduced reputation (2 + score/2000,
  no unique-client bonus), never countersigned weight.
- Amounts positive, ≤10 milestones, checked total; metrics validated
  (faults ≤ rows, checks_passed ≤ checks_total, reconciled ≥ 0).
- Verification fee capped at 0.1 token base units (1,000,000) so the paid
  read cannot become rent extraction.
- Funds conservation: paid + refunded = milestone amount, in one transaction;
  contract balance only decreases through release/resolve paths.
- Events on every transition; persistent storage with TTL extension.

## Known limits / not claimed
- No mainnet deployment, no audit, no real users yet.
- Seed demo runs on Circle testnet USDC (tx hashes in README); the
  contract itself is token-agnostic (SEP-41). Fault reporting is capped
  at 1000 bps of score, so invented faults can gain at most 10% before
  the client countersigns or disputes.
- `verify_receipt` is the on-chain paid-verification primitive; an x402 HTTP
  wrapper around it is roadmap, not shipped.
- Reputation is per-contract; portability across contracts is future work.
