#!/usr/bin/env bash
# Re-run the 27-pair host/guest WIT version matrix and compare it with the
# checked-in matrix-results.tsv. Run from the lesson directory after building
# kv-host and copying guest-0.2.0.wasm, guest-1.0.0.wasm and guest-1.1.0.wasm.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."
out=$(mktemp)
trap 'rm -f "$out"' EXIT
for host in 1.0.0 1.0.1 1.1.0 1.1.0-enum 1.1.0-param 2.0.0 0.2.0 0.2.1 0.3.0; do
  for guest in guest-1.0.0.wasm guest-1.1.0.wasm guest-0.2.0.wasm; do
    if ./target/release/kv-host "$host" "$guest" >/dev/null 2>&1; then
      printf '%s\t%s\tlinks\t0\n' "$host" "$guest" >>"$out"
    else
      printf '%s\t%s\tfails\t1\n' "$host" "$guest" >>"$out"
    fi
  done
done
links=$(grep -c $'\tlinks\t' "$out")
echo "$(wc -l <"$out") pairs, $links link"
diff -u matrix-results.tsv "$out"
echo 'matrix matches matrix-results.tsv'
