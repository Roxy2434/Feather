"""Feather optimization measurements; launch only hidden test modes, no image readback."""
import argparse
import json
from pathlib import Path
import re

from Measure import GpuCounters, digest, measure, stats

MODES = {'base': '--preview-test', 'direct': '--preview-test-direct', 'default': '--preview-test', 'legacy': '--preview-test-legacy',
         'dxva': '--preview-test-dxva', 'latency': '--preview-test-low-latency', 'amd': '--preview-test-amd'}
KEYS = ('private_working_set_bytes', 'private_commit_bytes', 'dedicated_gpu_bytes', 'shared_gpu_bytes', 'threads', 'handles')


def summarize(run, stage=None):
    points = run['samples']
    if stage == 7:
        # Pause at frame 30; infer actual pause window via gate timestamp emitted by worker.
        match = re.search(r'Stage S7:.*tick_ms=(\d+)', run['output'])
        begin = int(match[1]) if match else None
        focus = [] if begin is None else [s for s in points if begin + 350 <= s['tick_ms'] < begin + 1700]
    elif stage in (0, 1, 2, 3, 4, 5, 8):
        focus = [p for p in points if run['wall_ms'] - 1600 <= p['ms'] < run['wall_ms'] - 250]
    else:
        focus = [p for p in points if 1500 <= p['ms'] < 5500]
    run['window'] = {k: stats(s.get(k) for s in focus) for k in KEYS}
    run['all'] = {k: stats(s.get(k) for s in points) for k in KEYS}
    run['window_count'] = len(focus)
    cadence = re.search(r'intervals=(\d+) gaps_gt_1p5x=(\d+) max_gap_us=(\d+) loop_gap_us=(\d+)', run['output'])
    if cadence:
        run['return_proxy'] = dict(zip(('intervals', 'gaps_gt_1p5x', 'max_gap_us', 'loop_gap_us'), map(int, cadence.groups())))
    run['decode_active_samples'] = sum(any(v > 0 for v in s['video_decode_engines_pct'].values()) for s in focus if s.get('video_decode_engines_pct'))
    return run


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--exe', type=Path, default=Path('out/Feather.exe'))
    ap.add_argument('--baseline', type=Path, default=Path('out/baseline-0.1.0/Feather.exe'))
    ap.add_argument('--corpus', type=Path, required=True)
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--profiles', nargs='+', default=['720p30','4K30','4K60'])
    ap.add_argument('--variants', nargs='+', choices=MODES, default=['base','default'])
    ap.add_argument('--stages', action='store_true')
    ap.add_argument('--stages-low-latency', action='store_true')
    ap.add_argument('--replace', action='store_true', help='Measure 720p30 then 4K60 in the same process (base and default).')
    ap.add_argument('--pairs', type=int, default=4)
    args = ap.parse_args()
    args.stages = args.stages or args.stages_low_latency
    if args.pairs < 1:
        ap.error('--pairs must be positive')
    exe = str(args.exe.resolve(strict=True))
    originals = {'base': str(args.baseline.resolve(strict=True))} if 'base' in args.variants and not args.stages else {}
    counters = GpuCounters()
    results, clips = [], {}
    try:
        for profile in (['4K60'] if args.replace else args.profiles):
            clip = str((args.corpus / f'Feather {profile}.mp4').resolve(strict=True))
            clips[profile] = digest(clip)
            if args.replace:
                first = str((args.corpus / 'Feather 720p30.mp4').resolve(strict=True))
                clips['720p30'] = digest(first)
                order = [(v, '--replace-test', first) for v in ('base', 'default')]
            elif args.stages:
                order = [(f'S{i}', '--stage-low-latency' if args.stages_low_latency else '--stage', i) for i in range(9)]
            else:
                variants = args.variants
                order = [(v, MODES[v], None) for r in range(args.pairs) for v in (variants if r % 2 == 0 else variants[::-1])]
            for tag, mode, stage in order:
                artifact = originals.get(tag, exe)
                run = summarize(measure(artifact, clip, .1, counters, mode, stage, process_counts=args.stages), stage)
                if args.replace:
                    run['second_window'] = {k: stats(s.get(k) for s in run['samples'] if 8500 <= s['ms'] < 12500) for k in KEYS}
                    if run['returncode'] or not all(f'presents={n} loop_seeks=1 present_status_nonzero=0' in run['output'] for n in (192,372)):
                        raise ValueError(f'Wrong replace workload: {run["output"]}')
                crt = Path(artifact).with_name('vcruntime140.dll')
                run.update(profile=profile, variant=tag, exe_sha256=digest(artifact),
                           app_local_crt_sha256=digest(crt) if crt.exists() else None)
                results.append(run)
                mem = run['window']['private_working_set_bytes']
                gpu = run['window']['dedicated_gpu_bytes']
                print(profile, tag, 'rc', run['returncode'], 'n', run['window_count'],
                      'PWS MB', round(mem['p50']/1e6, 2) if mem else None,
                      'GPU MB', round(gpu['p50']/1e6, 2) if gpu else None, flush=True)
                if run['returncode'] != 0:
                    print(run['output'], flush=True)
                elif not args.stages:
                    presents = 372 if profile == '4K60' else 192
                    if f'presents={presents} loop_seeks=1 present_status_nonzero=0' not in run['output']:
                        raise ValueError(f'Wrong workload: {run["output"]}')
        args.out.parent.mkdir(parents=True, exist_ok=True)
        args.out.write_text(json.dumps({'mode': 'hidden preview', 'interval_ms': 100, 'clip_sha256': clips,
                                        'stages': args.stages, 'stages_low_latency': args.stages_low_latency, 'replace': args.replace, 'runs': results}, indent=2)+'\n', encoding='utf-8')
    finally:
        counters.close()


if __name__ == '__main__':
    main()
