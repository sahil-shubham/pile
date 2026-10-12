#!/usr/bin/env python3
"""Launches pile.app N times the way a person does (Launch Services, via `open`) and prints each
launch's PILE_BENCH records as JSON lines, with `open_to_exec_ms` added to the launch record: from
asking Launch Services to open the app to the kernel starting the process.

  bench_launch.py <pile.app> <runs> <scratch pile dir> [file to open]
"""
import json, subprocess, sys, tempfile, time
from pathlib import Path

app, runs, pile_dir = str(Path(sys.argv[1]).resolve()), int(sys.argv[2]), sys.argv[3]
files = sys.argv[4:5]
for _ in range(runs):
    with tempfile.NamedTemporaryFile("r", suffix=".jsonl") as out:
        opened_at_ms = time.time() * 1000
        subprocess.run(
            ["open", "-W", "-n", "--stdout", out.name,
             "--env", "PILE_BENCH=1", "--env", f"PILE_DIR={pile_dir}", "-a", app, *files],
            check=False,
        )
        for line in Path(out.name).read_text().splitlines():
            if not line.startswith("{"):
                continue
            record = json.loads(line)
            if record.get("k") == "launch" and record.get("exec_at_ms"):
                record["open_to_exec_ms"] = round(record["exec_at_ms"] - opened_at_ms, 2)
            print(json.dumps(record), flush=True)
