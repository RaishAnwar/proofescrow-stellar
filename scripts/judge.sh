#!/bin/bash
# One-command judge verification for ProofEscrow v2 (Stellar testnet, USDC seed).
# Usage: ./scripts/judge.sh [stellar-identity]
# Needs: stellar CLI + any Friendbot-funded testnet identity.
# No identity yet? Create one free:
#   stellar keys generate judge --network testnet
#   curl "https://friendbot.stellar.org/?addr=$(stellar keys public-key judge)"
set -euo pipefail
ID=CAYOQ7KSFV7AFO4GNX5LPETUJ7I53EN7D76YNVYCIF6NL2NFDDOJKISA
SRC="${1:-judge}"
if ! stellar keys public-key "$SRC" >/dev/null 2>&1; then
  echo "Identity '$SRC' not found. Create and fund a free testnet identity:"
  echo "  stellar keys generate $SRC --network testnet"
  echo "  curl \"https://friendbot.stellar.org/?addr=\$(stellar keys public-key $SRC)\""
  echo "Then re-run: ./scripts/judge.sh $SRC"
  exit 1
fi
echo "== Receipt agreement 0 milestone 1 (score 5100, paid 0.51 USDC, refunded 0.49) =="
stellar contract invoke --id "$ID" --network testnet --source-account "$SRC" \
  -- get_receipt --id 0 --milestone 1
echo "== Recompute milestone 2 score (expect 8075) =="
stellar contract invoke --id "$ID" --network testnet --source-account "$SRC" \
  -- compute_score --rows_checked 800 --min_rows 1000 --faults_found 7 \
     --checks_passed 40 --checks_total 50 \
     --reconciled_total 4000000 --target_reconciled 5000000
echo "== Freelancer reputation (expect 58 points, 2.51 USDC earned) =="
stellar contract invoke --id "$ID" --network testnet --source-account "$SRC" \
  -- reputation --freelancer GDQVKVEW7KIHFGVLE6PHDCPPN3TMFNFIGKJ3FRPDINNPPJGKW6OALIET
echo "Explorer: https://stellar.expert/explorer/testnet/contract/$ID"
