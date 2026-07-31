#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

FIXTURE="$ROOT/crates/aether-core/tests/fixtures/benchmark/vt-heavy.in"
RESULTS_DIR="$ROOT/target/benchmarks"
mkdir -p "$RESULTS_DIR"

timestamp="$(date +%Y%m%d-%H%M%S)"
result_file="$RESULTS_DIR/$timestamp.txt"
app_bin="$ROOT/target/release/aether-app"

cargo build -p aether-app --release

for scenario in one-local four-local two-local-two-ssh-sim; do
  ready_file="$(mktemp "${TMPDIR:-/tmp}/aether-ready.XXXXXX")"
  log_file="$(mktemp "${TMPDIR:-/tmp}/aether-benchmark.XXXXXX")"
  rm -f "$ready_file"

  "$app_bin" \
    --benchmark-scenario "$scenario" \
    --benchmark-fixture "$FIXTURE" \
    --benchmark-ready-file "$ready_file" \
    >"$log_file" 2>&1 &
  pid=$!

  ready_deadline=$((SECONDS + 10))
  while [[ ! -f "$ready_file" && $SECONDS -lt $ready_deadline ]]; do
    sleep 0.1
  done

  if [[ ! -f "$ready_file" ]]; then
    cat "$log_file" >&2
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    echo "benchmark scenario $scenario did not become ready" >&2
    exit 1
  fi

  ready_line="$(cat "$ready_file")"
  if [[ "$ready_line" != "scenario=$scenario elapsed_ms="* ]] || [[ ! "$ready_line" =~ elapsed_ms=[0-9]+$ ]]; then
    cat "$log_file" >&2
    echo "benchmark scenario $scenario wrote invalid readiness: $ready_line" >&2
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    exit 1
  fi
  rss_kb="$(ps -o rss= -p "$pid" | tr -d ' ')"
  printf '%s rss_kb=%s\n' "$ready_line" "$rss_kb" >>"$result_file"

  kill "$pid" 2>/dev/null || true
  wait "$pid" 2>/dev/null || true
  rm -f "$ready_file" "$log_file"
done

printf '%s\n' "$result_file"
