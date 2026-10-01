#!/usr/bin/env bash
# Lists make targets containing all given keywords.
# Usage: ./show-make.sh [keyword...]
set -euo pipefail

targets=$( (make -pRrq : 2>/dev/null || true) \
    | awk -F: '/^[a-zA-Z0-9][^$#\/\t=]*:([^=]|$)/ {print $1}' \
    | sort -u)

for keyword in "$@"; do
    targets=$(grep -F -- "$keyword" <<< "$targets" || true)
done

echo "$targets"
