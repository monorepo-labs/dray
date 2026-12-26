#!/usr/bin/env python3
"""Per-process CPU % and median footprint over a sample run: python3 -I cpu-by-proc.py results/samples/<name>/samples.csv"""
import csv, gzip, statistics, sys
from collections import defaultdict

rows = defaultdict(list)
for r in csv.DictReader((gzip.open if sys.argv[1].endswith(".gz") else open)(sys.argv[1], "rt")):
    rows[(r["pid"], r["exe"].rsplit("/", 1)[-1])].append(r)
for (pid, name), rs in sorted(rows.items(), key=lambda kv: kv[0][1]):
    a, b = rs[0], rs[-1]
    dt = (int(b["t_ns"]) - int(a["t_ns"])) or 1
    cpu = (int(b["cpu_user_ns"]) + int(b["cpu_sys_ns"]) - int(a["cpu_user_ns"]) - int(a["cpu_sys_ns"])) / dt * 100
    wake = (int(b["wakeups_idle"]) + int(b["wakeups_irq"]) - int(a["wakeups_idle"]) - int(a["wakeups_irq"])) / dt * 1e9
    mb = statistics.median(int(r["phys_footprint_b"]) for r in rs) / 2**20
    print(f"{pid:>7} {name[:40]:40} cpu {cpu:6.2f}%  wake/s {wake:7.1f}  {mb:7.1f} MB")
