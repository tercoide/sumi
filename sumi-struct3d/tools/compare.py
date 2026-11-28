#!/usr/bin/env python3
"""Compare two estru3D dumps (Gambas `Comparar.DumpModel` vs Rust `e3d dump`).

Lines are matched in order. Fields are tab separated; fields that parse as
numbers on both sides are compared with a tolerance relative to the largest
value of that record (so round-off noise on values that should be 0, e.g.
1e-12 next to forces of 100, is not reported); everything else must match
exactly. Use --per-value for a tolerance relative to each value instead.

usage: compare.py gambas.txt rust.txt [--rtol 1e-9] [--atol 1e-12] [--max 50]
exit code: 0 identical within tolerance, 1 differences, 2 usage error
"""
import argparse
import sys


def num(s):
    try:
        return float(s.replace(",", "."))
    except ValueError:
        return None


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("gambas")
    ap.add_argument("rust")
    ap.add_argument("--rtol", type=float, default=1e-9)
    ap.add_argument("--atol", type=float, default=1e-12)
    ap.add_argument("--max", type=int, default=50, help="max differences to print")
    ap.add_argument("--per-value", action="store_true", help="tolerance relative to each value, not to the record")
    a = ap.parse_args()

    def lines(p):
        with open(p, encoding="utf-8", errors="replace") as f:
            return [l.rstrip("\r\n") for l in f if l.strip()]

    g, r = lines(a.gambas), lines(a.rust)
    diffs = 0
    worst = 0.0

    def report(msg):
        nonlocal diffs
        diffs += 1
        if diffs <= a.max:
            print(msg)

    if len(g) != len(r):
        report(f"line count differs: gambas {len(g)}, rust {len(r)}")

    for i, (lg, lr) in enumerate(zip(g, r), start=1):
        fg, fr = lg.split("\t"), lr.split("\t")
        if len(fg) != len(fr):
            report(f"line {i}: field count {len(fg)} vs {len(fr)}\n  G: {lg}\n  R: {lr}")
            continue
        nums = [abs(x) for v in fg + fr if (x := num(v.strip())) is not None]
        line_scale = max(nums, default=0.0)
        for j, (vg, vr) in enumerate(zip(fg, fr), start=1):
            vg, vr = vg.strip(), vr.strip()
            ng, nr = num(vg), num(vr)
            if ng is not None and nr is not None:
                err = abs(ng - nr)
                scale = max(abs(ng), abs(nr)) if a.per_value else line_scale
                if err > a.atol + a.rtol * scale:
                    report(f"line {i} field {j} ({fg[0]} {fg[1] if len(fg) > 1 else ''}): {vg} vs {vr}")
                if scale > 0:
                    worst = max(worst, err / scale)
            elif vg != vr:
                report(f"line {i} field {j} ({fg[0]}): '{vg}' vs '{vr}'")

    if diffs > a.max:
        print(f"... {diffs - a.max} more")
    print(f"{len(g)} lines compared, {diffs} differences, worst relative error {worst:.3e}")
    return 1 if diffs else 0


if __name__ == "__main__":
    sys.exit(main())
