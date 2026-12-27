"""Paired hidden 4K60 comparisons; no image readback in these runs."""
import argparse
import json
from pathlib import Path
import statistics as stat
import math

from Measure import GpuCounters, digest, measure
from OptimizeBench import summarize

KEYS = ('private_working_set_bytes', 'private_commit_bytes', 'dedicated_gpu_bytes', 'shared_gpu_bytes')


def effect(reference, candidate):
    # Four paired run blocks, one-sided 95% t bounds (df=3).
    d = [(a-b)/a*100 for a,b in zip(reference, candidate)] if all(reference) else []
    if len(d) != 4:
        return None
    margin = 2.353363 * stat.stdev(d) / math.sqrt(len(d))
    return dict(pairs_pct=d, mean_pct=stat.mean(d), lower95_pct=stat.mean(d)-margin, upper95_pct=stat.mean(d)+margin)


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('lab', type=Path)
    ap.add_argument('--exe', type=Path, required=True)
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--quality', type=Path, required=True)
    args = ap.parse_args()
    d = args.lab.resolve(strict=True)
    plan = json.loads((d/'atlas-plan.json').read_text())
    quality = json.loads(args.quality.read_text())
    exe = args.exe.resolve(strict=True)
    assets = {name: d/name for name in ('Atlas Sparse.mp4','Atlas Pan.mp4','Atlas patch.mp4','Atlas poster.bgra')}
    hashes = {name: digest(path) for name,path in assets.items()}
    for name in ('Sparse','Pan'):
        assert hashes[f'Atlas {name}.mp4'] == plan['inputs'][name]['source_sha256']
    assert hashes['Atlas patch.mp4'] == plan['inputs']['Sparse']['atlas_sha256']
    assert hashes['Atlas poster.bgra'] == plan['inputs']['Sparse']['poster_sha256']
    assert plan['inputs']['Pan']['decision'] == 'original'
    coverage = {(name, variant) for name in ('Sparse','Pan') for variant in ('default','cached')} | {('Sparse','atlas')}
    if len(quality['runs']) != len(coverage) or {(r['profile'], r['variant']) for r in quality['runs']} != coverage:
        raise ValueError('Unexpected coverage in instrumented quality runs')
    atlas_quality = None
    for r in quality['runs']:
        src = 'Atlas patch.mp4' if r['variant'] == 'atlas' else f"Atlas {r['profile']}.mp4"
        if r['clip_sha256'] != hashes[src] or r['count'] != 372:
            raise ValueError('Quality evidence is for another workload')
        exact = not r['mismatched_indices'] and not r['mismatched_pts_indices']
        if r['variant'] == 'atlas':
            atlas_quality = exact
        elif not exact:
            raise ValueError('Full-source control did not match')
    counters = GpuCounters()
    runs, effects = [], {}
    try:
        for profile in ('Sparse','Pan'):
            variants = ['default','cached'] + (['atlas'] if profile == 'Sparse' else [])
            for block in range(4):
                for variant in (variants if block % 2 == 0 else reversed(variants)):
                    cmd = {'default':'--preview-test','cached':'--preview-test-cached','atlas':'--atlas-test'}[variant]
                    atlas = variant == 'atlas'
                    clip = 'Atlas patch.mp4' if atlas else f'Atlas {profile}.mp4'
                    extra = (str(assets['Atlas poster.bgra']),) if atlas else ()
                    r = summarize(measure(str(exe), str(assets[clip]), .1, counters, cmd, extra_args=extra))
                    r.update(profile=profile, block=block, variant=variant)
                    runs.append(r)
                    print(profile, block, variant, r['returncode'], 'PWS/VRAM MB',
                          *(round(r['window'][k]['p50']/1e6, 2) if r['window'][k] else None for k in (KEYS[0],KEYS[2])),
                          'CPU ms', r['cpu_ms'], flush=True)
                    expected = {'default':'variant=6 atlas=false cached=false', 'cached':'variant=7 atlas=false cached=true',
                                'atlas':'variant=3 atlas=true cached=false'}[variant]
                    if (r['returncode'] or 'presents=372 loop_seeks=1 present_status_nonzero=0' not in r['output']
                            or 'output=3840x2160' not in r['output'] or expected not in r['output']
                            or r['window_count'] < 30 or not r['decode_active_samples']):
                        raise RuntimeError(r['output'])
            by_variant = {v: [r for r in runs if r['profile'] == profile and r['variant'] == v] for v in variants}
            for baseline, test in [('default', 'cached')] + ([('default', 'atlas')] if 'atlas' in variants else []):
                a,b = by_variant[baseline],by_variant[test]
                effects[f'{profile}/{baseline}->{test}'] = {
                    **{k: effect(*[[r['window'][k]['p50'] if r['window'][k] else 0 for r in side] for side in (a,b)]) for k in KEYS},
                    'cpu_ms': effect([r['cpu_ms'] for r in a], [r['cpu_ms'] for r in b]),
                }
    finally:
        counters.close()
        args.out.write_text(json.dumps(dict(mode='hidden swapchain; no scanout', interval_ms=100,
            exe_sha256=digest(exe), crt_sha256=digest(exe.with_name('vcruntime140.dll')), inputs=hashes,
            quality_sha256=digest(args.quality), quality=[{k:v for k,v in r.items() if k not in ('frames','log')} for r in quality['runs']],
            atlas_quality_gate='PASS' if atlas_quality else 'FAIL',
            atlas_decision='LAB_ONLY_PENDING_DISPLAY_GATES' if atlas_quality else 'REJECT_KEEP_ORIGINAL',
            effects=effects, runs=runs), indent=2)+'\n')


if __name__ == '__main__':
    main()
