#!/usr/bin/env bash
# Drive the release app through every scripted scenario (real clicks and key presses on an
# offscreen window), then check frame pacing. Needs `cargo build --release -p oxi-app` first.
#
#   scripts/scenarios.sh                 every scenario, then the pacing check
#   scripts/scenarios.sh draw group      only these scenarios (no pacing check)
#   PACING_P99_MS=60 scripts/scenarios.sh   allow a slower machine (default 25 ms)
#
# A scenario passes when the app exits 0 and logs no QML error. Each one is a block in
# crates/oxi-app/qml/main.qml selected by OXIMAROON_SHOT_DRAG=<name>; a new scenario must be added
# to ALL below. Screenshots and logs go to target/sc-<name>.*. The pacing check runs the app's
# self-test three times and uses the best p99 of each of pan, zoom and resize.
set -uo pipefail
cd "$(dirname "$0")/.."

ALL="scale rotate draw style layers pen node bool paths text textsel pinch file corners clip svg png pdf
     arrange topath nodeadd group dock tab page pages steady
     recoverycrash recoveryrestore recoveryclean keymapa keymapb align openarg gradtool placeimage linkdrag guides richtext tabs scroll shapes radial pencurves textfade shadow shadowtool shadowfar shadowdrag shadowmove labelcolour labelscale groupenter labels labelsalong labelsmove sessionsave sessionrestore docshots"
pacing_limit=${PACING_P99_MS:-25}

export QT_QPA_PLATFORM=offscreen QT_QUICK_BACKEND=software
export OXIMAROON_RECOVERY_DIR=$PWD/target/rec
bin=./target/release/oximaroon
[ -x "$bin" ] || { echo "build the app first: cargo build --release -p oxi-app" >&2; exit 2; }

if [ $# -gt 0 ]; then kinds="$*"; check_pacing=0; else kinds="$ALL"; check_pacing=1; fi
fail=0
for k in $kinds; do
  # keymapb continues from the settings keymapa left behind; recoveryrestore from the snapshot
  # recoverycrash left behind, and sessionrestore from the session sessionsave left.
  [ "$k" = keymapb ] || rm -rf target/cfg
  mkdir -p target/cfg
  { [ "$k" = recoverycrash ] || [ "$k" = sessionsave ]; } && rm -rf target/rec
  # openarg opens the document the "file" scenario saved, passed as a command-line argument.
  args=""; [ "$k" = openarg ] && args=target/file-test.oxm
  XDG_CONFIG_HOME=$PWD/target/cfg OXIMAROON_SHOT_DRAG=$k OXIMAROON_SCREENSHOT=target/sc-$k.png \
    timeout 240 "$bin" $args > "target/sc-$k.log" 2>&1
  rc=$?
  err=$(grep -cE "TypeError|ReferenceError|Cannot (read|assign|call)|is not a function|Binding loop|Unable to assign" "target/sc-$k.log")
  echo "$k exit=$rc qmlerrors=$err"
  if [ $rc -ne 0 ] || [ "$err" -ne 0 ]; then
    fail=1
    if [ -n "${GITHUB_ACTIONS:-}" ]; then
      # An annotation shows on the run page; the last lines say why (a QML error, a crash, a timeout).
      why=$(grep -E "TypeError|ReferenceError|Cannot (read|assign|call)|is not a function|Binding loop|Unable to assign|qt.qpa|could not|Could not|error" "target/sc-$k.log" | head -3 | tr '\n' '|' | cut -c1-400)
      [ -n "$why" ] || why=$(tail -n 3 "target/sc-$k.log" | tr '\n' '|' | cut -c1-400)
      echo "::error title=scenario $k::exit=$rc qmlerrors=$err ${why}"
    fi
  fi
done

if [ "$check_pacing" -eq 1 ]; then
  # The demo: a plain screenshot of the 10,000-shape document.
  rm -rf target/cfg; mkdir -p target/cfg
  XDG_CONFIG_HOME=$PWD/target/cfg OXIMAROON_DEMO=1 OXIMAROON_SCREENSHOT=target/sc-demo.png \
    timeout 120 "$bin" > target/sc-demo.log 2>&1
  rc=$?; echo "demo exit=$rc"; [ $rc -eq 0 ] || fail=1

  : > target/pacing.txt
  for i in 1 2 3; do
    rm -rf target/cfg; mkdir -p target/cfg
    XDG_CONFIG_HOME=$PWD/target/cfg OXIMAROON_SELFTEST=1 timeout 200 "$bin" 2>&1 \
      | grep -E "selftest (pan|zoom|resize):" | sed 's/^qml: //' >> target/pacing.txt
  done
  python3 - "$pacing_limit" <<'PY' || fail=1
import re, sys
limit = float(sys.argv[1])
best = {}
for line in open("target/pacing.txt"):
    m = re.match(r"selftest (\w+): .*p99=([\d.]+)ms", line)
    if m:
        k, v = m.group(1), float(m.group(2))
        best[k] = min(v, best.get(k, v))
bad = False
for k in ("pan", "zoom", "resize"):
    v = best.get(k)
    state = "missing" if v is None else ("ok" if v <= limit else "TOO SLOW")
    print(f"pacing {k}: best p99 {v} ms (limit {limit} ms) {state}")
    if state != "ok": print(f"::error title=pacing {k}::best p99 {v} ms, limit {limit} ms, {state}")
    bad |= v is None or v > limit
sys.exit(1 if bad else 0)
PY
fi
[ "$fail" -eq 0 ] && echo "scenarios: PASS" || echo "scenarios: FAIL"
exit "$fail"
