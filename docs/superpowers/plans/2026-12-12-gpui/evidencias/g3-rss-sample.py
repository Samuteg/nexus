#!/usr/bin/env python3
"""Amostra Rss/Pss de smaps_rollup e VmHWM de /proc/<pid>/status.

Uso:
  python3 g3-rss-sample.py <binario> <nota> <ms> [saida-json]

Lanca o binario com NEXUS_GPUI_METRICS=1, amostra a cada 0,4 s ate o
processo sair, e grava todos os valores brutos. Platô = mediana das
amostras de Rss a partir de t >= 1,2 s (transitorio de carga descartado),
com min/max para transparencia. Pico = max(VmHWM).
"""
import json
import os
import statistics
import subprocess
import sys
import time
from pathlib import Path

bin_path, note, ms = sys.argv[1], sys.argv[2], int(sys.argv[3])
out = Path(sys.argv[4]) if len(sys.argv) > 4 else None
env = dict(os.environ)  # sessao Wayland real: XDG_RUNTIME_DIR, DBUS, WAYLAND_DISPLAY
env["NEXUS_GPUI_METRICS"] = "1"
proc = subprocess.Popen([bin_path, note, f"--quit-after-ms={ms}"],
                        stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env)
samples = []
t0 = time.monotonic()
while proc.poll() is None:
    try:
        sm = Path(f"/proc/{proc.pid}/smaps_rollup").read_text().splitlines()
        st = Path(f"/proc/{proc.pid}/status").read_text().splitlines()
        rss = int(next(l.split()[1] for l in sm if l.startswith("Rss:")))
        pss = int(next(l.split()[1] for l in sm if l.startswith("Pss:")))
        hwm = int(next(l.split()[1] for l in st if l.startswith("VmHWM:")))
        samples.append({"t_s": round(time.monotonic() - t0, 2),
                        "rss_kib": rss, "pss_kib": pss, "vmhwm_kib": hwm})
    except (FileNotFoundError, StopIteration, ProcessLookupError):
        break
    time.sleep(0.4)
_, err = proc.communicate(timeout=10)
err_txt = err.decode("utf-8", "replace")
plateau = [s["rss_kib"] for s in samples if s["t_s"] >= 1.2]
result = {
    "cmd": [bin_path, note, f"--quit-after-ms={ms}"],
    "exit": proc.returncode,
    "samples": samples,
    "plateau_rss_kib_median": int(statistics.median(plateau)) if plateau else None,
    "plateau_rss_kib_min": min(plateau) if plateau else None,
    "plateau_rss_kib_max": max(plateau) if plateau else None,
    "plateau_pss_kib_median": int(statistics.median(
        [s["pss_kib"] for s in samples if s["t_s"] >= 1.2])) if plateau else None,
    "peak_vmhwm_kib": max((s["vmhwm_kib"] for s in samples), default=None),
    "opened_us": next((int(tok.split("=")[1]) for tok in err_txt.split()
                       if tok.startswith("opened_us=")), None),
    "stderr_tail": err_txt[-300:],
}
text = json.dumps(result, indent=2, ensure_ascii=False)
if out:
    out.write_text(text + "\n")
print(text)
