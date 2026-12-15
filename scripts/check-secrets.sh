#!/usr/bin/env bash
# Oddiy sirlar skaneri (git'ga tushib qolmasin). CI'da qo'shimcha gitleaks ishlaydi.
set -uo pipefail
cd "$(dirname "$0")/.."
PATTERNS='(-----BEGIN [A-Z ]*PRIVATE KEY-----|AKIA[0-9A-Z]{16}|ghp_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{40,}|xox[baprs]-[A-Za-z0-9-]{10,}|sk-[A-Za-z0-9]{32,}|AIza[0-9A-Za-z_-]{35}|[0-9]{8,10}:AA[0-9A-Za-z_-]{33})'
FOUND=$(grep -rInE "$PATTERNS" . \
  --exclude-dir=target --exclude-dir=.git --exclude-dir=node_modules --exclude-dir=gen \
  --exclude=check-secrets.sh 2>/dev/null || true)
if [[ -n "$FOUND" ]]; then
  echo "❌ Ehtimoliy sir topildi:"; echo "$FOUND"; exit 1
fi
for f in .env *.pem *.key *.pfx *.p12; do
  if git ls-files --error-unmatch "$f" >/dev/null 2>&1; then echo "❌ Git'da maxfiy fayl: $f"; exit 1; fi
done
echo "✓ Sir topilmadi"
