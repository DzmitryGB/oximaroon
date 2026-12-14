#!/usr/bin/env python3
"""Compare benchmark results with the committed baseline (perf/baseline.json).

    perfcompare.py RESULTS.json BASELINE.json [--tolerance 0.10] [--floor-ms 0.3] [--update] [--force]

RESULTS.json is a flat {"metric": milliseconds} object written by scripts/perf.sh. A metric
regresses when it is more than TOLERANCE slower than the baseline AND slower by more than
FLOOR-MS in absolute terms (so a 0.01 ms -> 0.02 ms wobble does not fail the build). Exit status
1 means at least one regression. The baseline is machine-specific: when this machine's CPU is not
the one recorded in it, the comparison is skipped (exit 0) unless --force is given.
"""
import argparse
import json
import platform
import sys


def cpu_model() -> str:
    try:
        with open("/proc/cpuinfo") as f:
            for line in f:
                if line.startswith("model name"):
                    return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or platform.machine()


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("results")
    ap.add_argument("baseline")
    ap.add_argument("--tolerance", type=float, default=0.10)
    ap.add_argument("--floor-ms", type=float, default=0.5)
    ap.add_argument("--update", action="store_true", help="write RESULTS as the new baseline")
    ap.add_argument("--force", action="store_true", help="compare even on a different CPU")
    a = ap.parse_args()

    with open(a.results) as f:
        results = json.load(f)

    if a.update:
        doc = {"cpu": cpu_model(), "threads": __import__("os").cpu_count(), "metrics": results}
        with open(a.baseline, "w") as f:
            json.dump(doc, f, indent=2, sort_keys=True)
            f.write("\n")
        print(f"baseline written: {len(results)} metrics for {doc['cpu']}")
        return 0

    try:
        with open(a.baseline) as f:
            base = json.load(f)
    except FileNotFoundError:
        print(f"no baseline at {a.baseline}; run with --update on the reference machine to create it")
        return 0

    here = cpu_model()
    if base.get("cpu") != here and not a.force:
        print(f"baseline is from '{base.get('cpu')}', this machine is '{here}': comparison skipped "
              f"(use --force to compare anyway)")
        return 0

    metrics = base["metrics"]
    rows, bad = [], 0
    for name in sorted(results):
        new = results[name]
        old = metrics.get(name)
        if old is None:
            rows.append((name, None, new, "new"))
            continue
        delta = new - old
        rel = delta / old if old > 0 else 0.0
        if rel > a.tolerance and delta > a.floor_ms:
            status = "REGRESSION"
            bad += 1
        elif rel < -a.tolerance and -delta > a.floor_ms:
            status = "faster"
        else:
            status = "ok"
        rows.append((name, old, new, f"{status} ({rel * 100:+.0f}%)"))
    for name in sorted(set(metrics) - set(results)):
        rows.append((name, metrics[name], None, "missing from this run"))

    w = max(len(r[0]) for r in rows)
    print(f"{'metric'.ljust(w)}  {'baseline':>10}  {'now':>10}  status")
    for name, old, new, status in rows:
        o = "-" if old is None else f"{old:.3f}"
        n = "-" if new is None else f"{new:.3f}"
        print(f"{name.ljust(w)}  {o:>10}  {n:>10}  {status}")
    print()
    if bad:
        print(f"{bad} metric(s) slower than the baseline by more than {a.tolerance * 100:.0f}% "
              f"and {a.floor_ms} ms")
        return 1
    print(f"no regression beyond {a.tolerance * 100:.0f}% (floor {a.floor_ms} ms)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
