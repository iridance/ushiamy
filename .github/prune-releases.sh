#!/usr/bin/env bash
# 從標準輸入讀版本標籤，印出該刪除的舊版。保留規則：
#   大版號只留最新一個；其中的中間版號留最新 3 個；每個中間版號只留最新的小版號。
# 不是 vX.Y.Z 的標籤一律不處理。
set -euo pipefail

{ grep -E '^v[0-9]+\.[0-9]+\.[0-9]+$' || true; } | sort -rV | awk -F'[v.]' '
  NR == 1 { major = $2 }
  $2 == major && !($3 in seen) && minors < 3 { seen[$3]; minors++; next }
  { print }'
