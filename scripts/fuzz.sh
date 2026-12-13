#!/usr/bin/env bash
# Fuzzes the targets of frozen/fuzz/ (docs/adr/0048-fuzzing-with-cargo-fuzz-replayed-as-tests.md), each
# for a time and under a memory cap. Run it in `nix develop .#fuzz`:
#
#   scripts/fuzz.sh [--time SECONDS] [--memory MEGABYTES] [TARGET...]
#
# Every target by default (`cargo fuzz list --fuzz-dir fuzz`), 60 seconds and 2,048 MB each. A
# run starts from frozen/fuzz/regressions/<target>/ and grows its corpus in target/fuzz-corpus/<target>/,
# which is not committed. An input that fails lands in frozen/fuzz/artifacts/<target>/: shrink it with
# `cargo fuzz tmin --fuzz-dir fuzz <target> <input>` in frozen/, fix its cause with the test that fails
# first, then move it to frozen/fuzz/regressions/<target>/ under a name that says what it found; the
# fuzzed crate's tests replay it from then on.
#
# A fuzz build instruments the whole client: it refuses to start under 20 GB free.
set -euo pipefail
# The targets fuzz the frozen code, in its own workspace (docs/adr/0053-the-frozen-code-in-a-workspace-of-its-own.md).
cd "$(dirname "$0")/../frozen"

time=60
memory=2048
targets=()
while [ $# -gt 0 ]; do
  case "$1" in
    --time) time="$2"; shift 2 ;;
    --memory) memory="$2"; shift 2 ;;
    -*)
      echo "usage: scripts/fuzz.sh [--time SECONDS] [--memory MEGABYTES] [TARGET...]" >&2
      exit 2
      ;;
    *) targets+=("$1"); shift ;;
  esac
done

free=$(df --output=avail -BG . | tail -1 | tr -dc '0-9')
if [ "$free" -lt 20 ]; then
  echo "fuzz: ${free} GB free, under 20: free some space first (cargo clean)" >&2
  exit 1
fi

if [ ${#targets[@]} -eq 0 ]; then
  mapfile -t targets < <(cargo fuzz list --fuzz-dir fuzz)
fi

failed=()
for target in "${targets[@]}"; do
  printf '\n== %s, %s s under %s MB\n' "$target" "$time" "$memory"
  corpus="../target/fuzz-corpus/$target"
  mkdir -p "$corpus"
  # The first folder takes what the run finds; the regressions are read only.
  if ! cargo fuzz run --fuzz-dir fuzz "$target" "$corpus" "fuzz/regressions/$target" -- \
    -max_total_time="$time" -rss_limit_mb="$memory" -malloc_limit_mb="$memory"; then
    failed+=("$target")
  fi
done

if [ ${#failed[@]} -gt 0 ]; then
  echo "fuzz: failures in ${failed[*]}; their inputs are in frozen/fuzz/artifacts/" >&2
  exit 1
fi
echo "fuzz: every target ran ${time} s without a failure"
