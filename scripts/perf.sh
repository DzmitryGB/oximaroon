#!/usr/bin/env bash
# Performance gate: run the benchmarks, check every budget in the README, and compare the numbers
# with the committed baseline (perf/baseline.json), failing on a regression of more than 10%.
#
#   scripts/perf.sh                  run everything and compare with the baseline
#   scripts/perf.sh --update         run everything and record the result as the new baseline
#   scripts/perf.sh --slack 4        multiply every budget by 4 (shared CI runners are slow)
#   scripts/perf.sh --no-baseline    budgets only, no comparison (CI: the baseline is machine-specific)
#   scripts/perf.sh --runs 9         attempts per benchmark (default 5; 9 for --update, so the baseline
#                                    is a true best case and not an unlucky run)
#   scripts/perf.sh --tolerance 0.2  allowed slowdown (default 0.10); --floor-ms F ignores changes below F ms
#
# Each benchmark runs several times and the best (lowest) value of each metric is used: on a laptop
# the noise is nearly all in one direction (a busy core, a hot CPU), so the minimum is the stable
# number. A benchmark meets its budget if any attempt did. The baseline records the CPU it was
# measured on; on another CPU the comparison is skipped, because its numbers would mean nothing.
set -uo pipefail
cd "$(dirname "$0")/.."

slack=1 runs="" tolerance=0.10 floor=0.5 update=0 compare=1
while [ $# -gt 0 ]; do
  case "$1" in
    --slack) slack=$2; shift 2 ;;
    --runs) runs=$2; shift 2 ;;
    --tolerance) tolerance=$2; shift 2 ;;
    --floor-ms) floor=$2; shift 2 ;;
    --update) update=1; shift ;;
    --no-baseline) compare=0; shift ;;
    -h|--help) sed -n '2,15p' "$0"; exit 0 ;;
    *) echo "unknown option $1" >&2; exit 2 ;;
  esac
done

if [ -z "$runs" ]; then if [ "$update" -eq 1 ]; then runs=9; else runs=5; fi; fi
out=target/perf
rm -rf "$out"; mkdir -p "$out"
cargo build --release -p oxi-bench || exit 2

budget=$(python3 -c "print(16.0 * $slack)")
fail=0

# Frame benchmarks: pan, zoom, cold start and dragging 1,000 objects.
for mode in cold pan zoom drag; do
  ok=0
  for i in $(seq 1 "$runs"); do
    if ./target/release/oxi-bench --mode "$mode" --budget-ms "$budget" --json "$out/$mode.$i.json" > "$out/$mode.$i.log" 2>&1; then
      ok=1
    fi
  done
  tail -n 2 "$out/$mode.1.log" | sed "s/^/$mode: /"
  if [ "$ok" -ne 1 ]; then echo "FAIL: $mode missed its budget (p95 <= ${budget} ms) in every attempt"; fail=1; fi
done

# Document core: open, hit test, snap, undo and redo on 100,000 objects, in both layouts.
for layout in groups flat; do
  flag=""; [ "$layout" = flat ] && flag="--flat"
  ok=0
  for i in $(seq 1 "$runs"); do
    if ./target/release/docbench $flag --slack "$slack" --json "$out/doc-$layout.$i.json" > "$out/doc-$layout.$i.log" 2>&1; then
      ok=1
    fi
  done
  grep -E "FAIL|slowest|load" "$out/doc-$layout.1.log" | sed "s/^/doc-$layout: /"
  if [ "$ok" -ne 1 ]; then echo "FAIL: document core ($layout) missed a budget in every attempt"; fail=1; fi
done

# Collapse the attempts to the best value of each metric.
python3 - "$out" <<'PY' || fail=1
import glob, json, sys
out = sys.argv[1]
res = {}
def best(prefix, pattern, keys=None):
    runs = [json.load(open(p)) for p in sorted(glob.glob(pattern))]
    for k in (keys or (runs[0].keys() if runs else [])):
        if k == "mode" or k.endswith("max_ms") and keys is None:
            continue
        vals = [r[k] for r in runs if k in r]
        if vals:
            res[f"{prefix}.{k}"] = min(vals)
for mode in ("cold", "pan", "zoom", "drag"):
    best(mode, f"{out}/{mode}.*.json", ["p95_ms", "submit_p95_ms"])
for layout in ("groups", "flat"):
    best(f"doc-{layout}", f"{out}/doc-{layout}.*.json")
if not res:
    sys.exit("no results were produced")
json.dump(res, open(f"{out}/results.json", "w"), indent=2, sort_keys=True)
print(f"{len(res)} metrics -> {out}/results.json")
PY

if [ "$update" -eq 1 ]; then
  [ "$fail" -eq 0 ] || { echo "not updating the baseline: a budget was missed"; exit 1; }
  python3 scripts/perfcompare.py "$out/results.json" perf/baseline.json --update
  exit $?
fi
if [ "$compare" -eq 1 ]; then
  python3 scripts/perfcompare.py "$out/results.json" perf/baseline.json \
    --tolerance "$tolerance" --floor-ms "$floor" || fail=1
fi
[ "$fail" -eq 0 ] && echo "performance gate: PASS" || echo "performance gate: FAIL"
exit "$fail"
