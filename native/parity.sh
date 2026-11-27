#!/bin/sh
# Prints the parity score from native/PARITY.md: (built and checked + half of built unchecked) / all.
f="$(dirname "$0")/PARITY.md"
x=$(grep -c '^- \[x\]' "$f"); h=$(grep -c '^- \[~\]' "$f"); o=$(grep -c '^- \[ \]' "$f")
t=$((x + h + o))
awk -v x="$x" -v h="$h" -v t="$t" 'BEGIN { printf "%d checked, %d unchecked, %d missing of %d: %.1f%%\n", x, h, t - x - h, t, (x + h / 2) * 100 / t }'
