#!/usr/bin/env python3
"""F0 baseline: measure NEXUS (egui) cold open and RSS with --screenshot.

Why this exists: /usr/bin/time is not installed on this machine, so we use a
documented equivalent -- Python's monotonic clock for wall time and sampled
/proc/<pid>/status VmRSS for resident memory (plus getrusage as a cross-check).

The --screenshot path in crates/nexus-ui/src/main.rs renders 120 frames,
writes one PNG and calls ViewportCommand::Close, so the process is bounded.

Exact command used in F0 (from /home/void/Projects/nexus/app):
  python3 ../docs/superpowers/plans/2026-12-12-gpui/evidencias/measure_egui.py \
    target/release/nexus \
    ../docs/superpowers/plans/2026-12-12-gpui/evidencias/f0-egui-medicoes.json \
    --runs 3 --shots /tmp/qa-f0-baseline/shots

Requires: Linux /proc, python3. No third-party packages.
"""
import argparse
import hashlib
import json
import os
import platform
import resource
import statistics
import subprocess
import time
from pathlib import Path


def read_rss_kb(pid):
    """Current resident set size in KiB from /proc/<pid>/status (Linux)."""
    try:
        with open(f"/proc/{pid}/status", encoding="utf-8") as fh:
            for line in fh:
                if line.startswith("VmRSS:"):
                    return int(line.split()[1])
    except OSError:
        return None
    return None


def sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def commit_short(repo):
    try:
        return subprocess.check_output(
            ["git", "rev-parse", "--short", "HEAD"], cwd=repo, text=True
        ).strip()
    except Exception:
        return None


def one_run(binary, shot, interval_s=0.02):
    shot = Path(shot)
    if shot.exists():
        shot.unlink()
    cmd = [str(binary), "--screenshot", str(shot)]
    t0 = time.monotonic()
    proc = subprocess.Popen(
        cmd, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True
    )
    samples = []          # [elapsed_s, rss_kib] while the process is alive
    t_first_shot = None   # wall time until the PNG exists (cold open to image)
    while proc.poll() is None:
        elapsed = time.monotonic() - t0
        rss = read_rss_kb(proc.pid)
        if rss is not None:
            samples.append([round(elapsed, 4), rss])
        if t_first_shot is None and shot.exists():
            t_first_shot = round(time.monotonic() - t0, 4)
        time.sleep(interval_s)
    stdout, stderr = proc.communicate()
    wall = round(time.monotonic() - t0, 4)
    rss_values = [v for _, v in samples]
    return {
        "command": " ".join(cmd),
        "exit_code": proc.returncode,
        "wall_s": wall,
        "time_to_screenshot_s": t_first_shot,
        "rss_peak_kib": max(rss_values) if rss_values else None,
        "rss_last_kib": rss_values[-1] if rss_values else None,
        "samples": samples,
        "stdout": stdout.strip(),
        "stderr": stderr.strip(),
        "screenshot": str(shot),
        "screenshot_bytes": shot.stat().st_size if shot.exists() else None,
        "screenshot_sha256": sha256(shot) if shot.exists() else None,
    }


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("binary", help="path to the release nexus binary")
    ap.add_argument("out_json", help="where to write the raw measurements")
    ap.add_argument("--runs", type=int, default=3)
    ap.add_argument("--shots", default="/tmp/qa-f0-baseline/shots")
    ap.add_argument("--repo", default="/home/void/Projects/nexus")
    args = ap.parse_args()

    binary = Path(args.binary).resolve()
    shots_dir = Path(args.shots)
    shots_dir.mkdir(parents=True, exist_ok=True)
    runs = []
    for i in range(1, args.runs + 1):
        shot = shots_dir / f"egui-f0-run{i}.png"
        runs.append(one_run(binary, shot))
        if i < args.runs:
            time.sleep(1.0)  # let memory/CPU settle between runs

    walls = [r["wall_s"] for r in runs]
    peaks = [r["rss_peak_kib"] for r in runs if r["rss_peak_kib"] is not None]
    to_shot = [r["time_to_screenshot_s"] for r in runs
               if r["time_to_screenshot_s"] is not None]
    report = {
        "phase": "F0",
        "metric": "egui cold open + RSS idle (via --screenshot)",
        "commit": commit_short(args.repo),
        "binary": str(binary),
        "binary_sha256": sha256(binary),
        "machine": {
            "hostname": platform.node(),
            "kernel": platform.platform(),
            "arch": platform.machine(),
            "cpu": next(
                (l.split(":", 1)[1].strip() for l in
                 open("/proc/cpuinfo", encoding="utf-8") if "model name" in l),
                "unknown",
            ),
            "logical_cpus": os.cpu_count(),
        },
        "env": {
            "WAYLAND_DISPLAY": os.environ.get("WAYLAND_DISPLAY"),
            "DISPLAY": os.environ.get("DISPLAY"),
            "XDG_SESSION_TYPE": os.environ.get("XDG_SESSION_TYPE"),
        },
        "method": (
            "wall/render: time.monotonic around the --screenshot process; "
            "RSS: sampled VmRSS from /proc/<pid>/status every 20 ms; "
            "cross-check: resource.getrusage(RUSAGE_CHILDREN).ru_maxrss (KiB)"
        ),
        "getrusage_children_maxrss_kib": resource.getrusage(
            resource.RUSAGE_CHILDREN
        ).ru_maxrss,
        "runs": runs,
        "summary": {
            "wall_s": {
                "raw": walls,
                "median": round(statistics.median(walls), 4),
            },
            "time_to_screenshot_s": {
                "raw": to_shot,
                "median": round(statistics.median(to_shot), 4) if to_shot else None,
            },
            "rss_peak_kib": {
                "raw": peaks,
                "median": round(statistics.median(peaks), 1) if peaks else None,
            },
        },
    }
    out = Path(args.out_json)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n",
                   encoding="utf-8")
    print(f"commit={report['commit']} binary_sha256={report['binary_sha256']}")
    print(f"WAYLAND_DISPLAY={report['env']['WAYLAND_DISPLAY']} "
          f"DISPLAY={report['env']['DISPLAY']} "
          f"XDG_SESSION_TYPE={report['env']['XDG_SESSION_TYPE']}")
    for i, r in enumerate(runs, 1):
        print(f"run{i}: exit={r['exit_code']} wall={r['wall_s']}s "
              f"to_shot={r['time_to_screenshot_s']}s "
              f"rss_peak={r['rss_peak_kib']}KiB rss_last={r['rss_last_kib']}KiB")
    s = report["summary"]
    print(f"median: wall={s['wall_s']['median']}s "
          f"to_shot={s['time_to_screenshot_s']['median']}s "
          f"rss_peak={s['rss_peak_kib']['median']}KiB")
    print(f"getrusage(RUSAGE_CHILDREN).ru_maxrss="
          f"{report['getrusage_children_maxrss_kib']}KiB")
    print(f"raw JSON: {out}")


if __name__ == "__main__":
    main()
