#!/usr/bin/env bash
# The analyses of V2 against the current app's own code, value by value.
#
# Each crates/*/tests/support/<name>_ref.mjs loads the current app's modules
# under node, runs the jobs its cards run and writes what came out. The
# #[ignore]d tests run the same jobs in Rust and compare. A change on either
# side that moves a number fails here, naming the number.
#
#   v2/identity.sh [folder]      where the references go (default: a temporary folder)
#   v2/identity.sh --keep [folder]   use references already there
#
# Needs node, cargo and a pack in v2/pack (cargo run --release -p sbmm-pack -- .. pack <date>).
set -euo pipefail
cd "$(dirname "$0")"
keep=0; [ "${1:-}" = "--keep" ] && { keep=1; shift; }
out="${1:-$(mktemp -d)}"; mkdir -p "$out"; out="$(cd "$out" && pwd)"

for f in crates/*/tests/support/*_ref.mjs; do
  name="$(basename "$f" _ref.mjs)"
  mkdir -p "$out/$name"
  ref="$out/$name/${name}_ref.json"
  if [ "$keep" = 0 ] || [ ! -s "$ref" ]; then
    t=$SECONDS
    node --max-old-space-size=8192 "$f" "$ref" > "$out/$name/log" 2>&1 || { cat "$out/$name/log"; echo "reference $name failed"; exit 1; }
    echo "reference $name  $((SECONDS - t)) s"
  fi
  if [ "$name" = compute ]; then export SBMM_JS_REF="$ref"
  else export "SBMM_JS_REF_$(echo "$name" | tr a-z A-Z)=$ref"; fi
done

cargo test --release -p sbmm-core -p sbmm-kernels -p sbmm-compute -- --ignored
echo "identity: every analysis agrees with the current app"
