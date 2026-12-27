"""Windows-only decode-to-EOF pilot (not playback); Python is not part of Feather."""
import argparse
import ctypes as c
from ctypes import wintypes as w
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys
import time

k32 = c.WinDLL("kernel32", use_last_error=True)
pdh = c.WinDLL("pdh")


def bind(dll, name, result, *args):
    fn = getattr(dll, name)
    fn.restype, fn.argtypes = result, args
    return fn


class Memory(c.Structure):
    _fields_ = [("cb", w.DWORD), ("faults", w.DWORD)] + [
        (name, c.c_size_t) for name in (
            "peak_ws", "ws", "peak_paged", "paged", "peak_nonpaged", "nonpaged",
            "pagefile", "peak_pagefile", "private_commit", "private_ws",
        )
    ] + [("shared_commit", c.c_uint64)]


class PdhValue(c.Structure):
    _fields_ = [("status", w.DWORD), ("number", c.c_double)]


class PdhItem(c.Structure):
    _fields_ = [("name", w.LPWSTR), ("value", PdhValue)]


H = w.HANDLE
D = w.DWORD
LPD = c.POINTER(D)
open_process = bind(k32, "OpenProcess", H, D, w.BOOL, D)
tick_ms = bind(k32, "GetTickCount64", c.c_uint64)
close_handle = bind(k32, "CloseHandle", w.BOOL, H)
mem_info = bind(k32, "K32GetProcessMemoryInfo", w.BOOL, H, c.POINTER(Memory), D)
get_times = bind(k32, "GetProcessTimes", w.BOOL, H, *([c.POINTER(c.c_uint64)] * 4))
popen = bind(pdh, "PdhOpenQueryW", D, w.LPCWSTR, c.c_size_t, c.POINTER(H))
padd = bind(pdh, "PdhAddEnglishCounterW", D, H, w.LPCWSTR, c.c_size_t, c.POINTER(H))
pcollect = bind(pdh, "PdhCollectQueryData", D, H)
parray = bind(pdh, "PdhGetFormattedCounterArrayW", D, H, D, LPD, LPD, c.c_void_p)
pclose = bind(pdh, "PdhCloseQuery", D, H)


class GpuCounters:
    paths = {
        "video_decode_engines_pct": r"\GPU Engine(*)\Utilization Percentage",
        "dedicated_gpu_bytes": r"\GPU Process Memory(*)\Dedicated Usage",
        "shared_gpu_bytes": r"\GPU Process Memory(*)\Shared Usage",
    }

    def __init__(self):
        self.query, self.handles, self.add_status = H(), {}, {}
        status = popen(None, 0, c.byref(self.query))
        if status:
            raise OSError(f"PdhOpenQuery: 0x{status:08x}")
        for key, path in self.paths.items():
            handle = H()
            status = padd(self.query, path, 0, c.byref(handle))
            self.add_status[key] = f"0x{status:08x}"
            if status == 0:
                self.handles[key] = handle
        pcollect(self.query)

    def sample(self, pid):
        result = {key: None for key in self.paths}
        if pcollect(self.query):
            return result
        prefix = f"pid_{pid}_"
        for key, handle in self.handles.items():
            size, count = D(), D()
            if parray(handle, 0x200, c.byref(size), c.byref(count), None) != 0x800007D2 or not size.value:
                continue
            buf = c.create_string_buffer(size.value)
            if parray(handle, 0x200, c.byref(size), c.byref(count), buf):
                continue
            rows = c.cast(buf, c.POINTER(PdhItem))
            matches = {}
            for i in range(count.value):
                item = rows[i]
                name = (item.name or "").lower()
                if item.value.status > 1 or not name.startswith(prefix):
                    continue
                if key == "video_decode_engines_pct" and "engtype_videodecode" not in name:
                    continue
                matches[name] = item.value.number
            if matches:
                result[key] = matches if key == "video_decode_engines_pct" else int(sum(matches.values()))
        return result

    def close(self):
        pclose(self.query)


def stats(values):
    seq = sorted(v for v in values if v is not None)
    if not seq:
        return None
    return {"n": len(seq), "p50": seq[math.ceil(len(seq) * 0.50) - 1],
            "p95": seq[math.ceil(len(seq) * 0.95) - 1], "max_observed": seq[-1]}


def measure(exe, clip, interval, counters, mode, stage=None, process_counts=False, extra_args=()):
    if process_counts:
        import psutil
    args = [exe, mode, clip, *extra_args] if stage is None else [exe, mode, str(stage), clip, *extra_args]
    start = time.perf_counter()
    with subprocess.Popen(args, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, text=True, creationflags=subprocess.CREATE_NO_WINDOW) as proc:
        handle = open_process(0x0410, False, proc.pid)
        if not handle:
            raise c.WinError(c.get_last_error())
        try:
            points, next_at = [], start
            counts = psutil.Process(proc.pid) if process_counts else None
            while proc.poll() is None:
                now = time.perf_counter()
                m = Memory()
                m.cb = c.sizeof(m)
                valid = mem_info(handle, c.byref(m), m.cb)
                row = {"ms": (now - start) * 1000, "tick_ms": tick_ms(),
                       "private_working_set_bytes": m.private_ws if valid else None,
                       "private_commit_bytes": m.private_commit if valid else None,
                       "working_set_bytes": m.ws if valid else None}
                if counts is not None:
                    try:
                        row.update(threads=counts.num_threads(), handles=counts.num_handles())
                    except psutil.Error:
                        pass
                if counters is not None:
                    row.update(counters.sample(proc.pid))
                points.append(row)
                next_at += interval
                while next_at < time.perf_counter():
                    next_at += interval
                try:
                    proc.wait(timeout=max(0.001, next_at - time.perf_counter()))
                except subprocess.TimeoutExpired:
                    pass
            end = time.perf_counter()
            t = [c.c_uint64() for _ in range(4)]
            cpu = (t[2].value + t[3].value) if get_times(handle, *(c.byref(x) for x in t)) else None
        finally:
            close_handle(handle)
        text = proc.communicate()[0].strip()
        keys = ("private_working_set_bytes", "private_commit_bytes", "working_set_bytes",
                "dedicated_gpu_bytes", "shared_gpu_bytes")
        result = {"pid": proc.pid, "returncode": proc.returncode, "output": text,
                  "wall_ms": (end - start) * 1000, "cpu_ms": None if cpu is None else cpu / 10000,
                  "actual_sample_spacing_ms": stats(b["ms"] - a["ms"] for a, b in zip(points, points[1:])),
                  "samples": points, **{key: stats(row.get(key) for row in points) for key in keys}}
        engine = [max(row["video_decode_engines_pct"].values()) for row in points
                  if row.get("video_decode_engines_pct")]
        result["max_video_decode_engine_pct_by_sample"] = stats(engine)
        return result


def digest(name):
    with open(name, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("exe", type=lambda v: str(Path(v).resolve(strict=True)))
    p.add_argument("clip", type=lambda v: str(Path(v).resolve(strict=True)))
    p.add_argument("--interval-ms", type=int, default=100)
    p.add_argument("--runs", type=int, default=3)
    p.add_argument("--no-gpu", action="store_true")
    p.add_argument("--mode", choices=("decode", "preview"), default="decode")
    p.add_argument("--out", type=Path, required=True)
    args = p.parse_args()
    if args.interval_ms < 20 or args.runs < 1:
        p.error("interval must be >=20 ms; runs must be positive")
    gpu = None if args.no_gpu else GpuCounters()
    try:
        mode = "--preview-test" if args.mode == "preview" else "--decode-probe"
        label = "hidden paced preview (not display scan-out)" if args.mode == "preview" else "decode-only CLI, unpaced, no presentation"
        runs = [measure(args.exe, args.clip, args.interval_ms / 1000, gpu, mode) for _ in range(args.runs)]
        report = {"workload": label, "declared_interval_ms": args.interval_ms,
                  "windows": sys.getwindowsversion().build, "exe_sha256": digest(args.exe),
                  "clip_sha256": digest(args.clip), "gpu_counter_add_status": gpu.add_status if gpu else None,
                  "runs": runs}
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")
        for r in runs:
            print(json.dumps({k: v for k, v in r.items() if k != "samples"}))
        return int(any(r["returncode"] != 0 for r in runs))
    finally:
        if gpu:
            gpu.close()


if __name__ == "__main__":
    raise SystemExit(main())
