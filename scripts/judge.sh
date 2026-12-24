#!/bin/bash
# One-command judge verification for ProofEscrow (Stellar testnet).
# Usage: ./scripts/judge.sh [stellar-identity]
# Needs: stellar CLI + any Friendbot-funded testnet identity.
set -euo pipefail
ID=CAFGV7K6NDR5LBMRK7KWFEWNO2UDX7HNJ5XUGJ33WZWSA4XTNUT4LYEK
SRC="${1:-judge}"
echo "== Receipt agreement 0 milestone 1 (score 5000, paid 0.25, refunded 0.25) =="
stellar contract invoke --id "$ID" --network testnet --source-account "$SRC" \
  -- get_receipt --id 0 --milestone 1
echo "== Recompute milestone 2 score (expect 8000) =="
stellar contract invoke --id "$ID" --network testnet --source-account "$SRC" \
  -- compute_score --rows_checked 800 --min_rows 1000 --checks_passed 40 \
     --checks_total 50 --reconciled_total 4000000 --target_reconciled 5000000
echo "== Freelancer reputation (expect 58 points) =="
stellar contract invoke --id "$ID" --network testnet --source-account "$SRC" \
  -- reputation --freelancer GDQVKVEW7KIHFGVLE6PHDCPPN3TMFNFIGKJ3FRPDINNPPJGKW6OALIET
echo "Explorer: https://stellar.expert/explorer/testnet/contract/$ID"
