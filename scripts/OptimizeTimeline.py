"""Compare per-frame SHA-256 and source PTS at actual preview backbuffers, with instrumentation isolated from benchmarks."""
import argparse
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

from Quality import once, sha


CODE = '''
// This function exists only in the temporary quality-validation build.
pub fn quality_capture(p: Plan, dev: u64, ctx: u64, first: bool) -> i32 needs { feather.render.Gpu, feather.com.Call, std.Unsafe, feather.win.Api } {
    let o = feather.com.Out { value: 0 }
    let hr = backbuffer(p.swap, mut o)
    if hr < 0 { return hr }
    let back = o.value
    defer feather.com.release(back)
    let desc = feather.render.Texture { w: p.w, h: p.h, mips: 1, array_size: 1, format: 87, samples: 1, quality: 0, usage: 3, bind: 0, cpu: 0x20000, misc: 0 }
    hr = feather.render.Gpu.texture(feather.com.slot(dev, 5), dev, desc, 0, mut o)
    if hr < 0 { return hr }
    let staging = o.value
    defer feather.com.release(staging)
    feather.render.Gpu.copy(feather.com.slot(ctx, 47), ctx, staging, back)
    feather.render.Gpu.end(feather.com.slot(ctx, 28), ctx, p.query)
    feather.render.Gpu.flush(feather.com.slot(ctx, 111), ctx)
    hr = feather.render.wait_for_completion(dev, ctx, p.query)
    if hr < 0 { return hr }
    let m = feather.render.Mapped { data: 0, pitch: 0, depth_pitch: 0 }
    hr = feather.render.Gpu.map(feather.com.slot(ctx, 14), ctx, staging, 0, 1, 0, mut m)
    if hr < 0 { return hr }
    defer feather.render.Gpu.unmap(feather.com.slot(ctx, 15), ctx, staging, 0)
    if m.data == 0 || m.pitch < p.w * 4 { return -1 }
    if m.pitch != p.w * 4 { return -2 }
    feather.render.Gpu.quality_hash(0x41, 0, 0, m.data, m.pitch * p.h, mut digest, 32)
}
'''
CODE = CODE.replace('first: bool', 'mut digest: feather.render.QualityDigest')


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('--corpus', type=Path, required=True)
    ap.add_argument('--out', type=Path, required=True)
    ap.add_argument('--profiles', nargs='+', default=['720p30','4K30','4K60'])
    ap.add_argument('--all-variants', action='store_true')
    ap.add_argument('--atlas-lab', type=Path, help='Compare full-source, cached and atlas backbuffers on lab clips')
    ap.add_argument('--toolchain', type=Path, default=Path(r'D:\project\blood-tools'))
    args = ap.parse_args()
    project = Path(__file__).resolve().parents[1]
    corpus = args.corpus.resolve(strict=True)
    result = []
    bad = False
    with tempfile.TemporaryDirectory(prefix='feather-opt-timeline-') as temp:
        root = Path(temp) / 'src'
        root.mkdir()
        for p in project.glob('*.blood'):
            shutil.copyfile(p, root / p.name)
        p = root / 'presenter.blood'
        p.write_text(p.read_text(encoding='utf-8') + CODE, encoding='utf-8')
        p = root / 'render.blood'
        p.write_text(once(p.read_text(encoding='utf-8'), 'pub extern service Gpu {', '''@repr(C) @derive(Copy)
pub struct QualityDigest { a: u64, b: u64, c: u64, d: u64 }

pub extern service Gpu {
    fn quality_hash(alg: u64, secret: u64, secret_bytes: u32, input: u64, bytes: u32, mut output: QualityDigest, output_bytes: u32) -> i32 = "BCryptHash"'''), encoding='utf-8')
        p = root / 'package.blood'
        s = once(p.read_text(encoding='utf-8'), 'symbols: [', 'symbols: ["BCryptHash",')
        p.write_text(once(s, 'libs: [', 'libs: ["bcrypt",'), encoding='utf-8')
        p = root / 'playback.blood'
        s = once(p.read_text(encoding='utf-8'), '            let shown = feather.presenter.present(p)', '''            let digest = feather.render.QualityDigest { a: 0, b: 0, c: 0, d: 0 }
            let capture = feather.presenter.quality_capture(p, dev, ctx, mut digest)
            if capture < 0 { return error("quality digest", capture)? }
            std.sys.Stdio.write_out("Frame ${frames} ${packet.pts} ${digest.a} ${digest.b} ${digest.c} ${digest.d}\\n")?
            let shown = feather.presenter.present(p)''')
        p.write_text(s, encoding='utf-8')
        setup = str(args.toolchain.resolve() / 'Use-Blood.ps1').replace("'", "''")
        cmd = (f"$ErrorActionPreference='Stop'; & '{setup}'; "
               "$env:BLOOD_DB=(Join-Path (Split-Path -Parent (Get-Location).Path) 'db'); "
               "blood build --release -o FeatherQuality.exe; exit $LASTEXITCODE")
        subprocess.run(['powershell.exe', '-NoProfile', '-Command', cmd], cwd=root, check=True)
        exe = root / 'FeatherQuality.exe'
        cases = []
        if args.atlas_lab:
            lab = args.atlas_lab.resolve(strict=True)
            for title in ('Sparse', 'Pan'):
                src = str(lab / f'Atlas {title}.mp4')
                variants = [('default', ['--preview-test', src], True), ('cached', ['--preview-test-cached', src], True)]
                if title == 'Sparse':
                    variants.append(('atlas', ['--atlas-test', str(lab/'Atlas patch.mp4'), str(lab/'Atlas poster.bgra')], False))
                cases.append((title, 372, variants))
        else:
            for profile in args.profiles:
                src = str(corpus / f'Feather {profile}.mp4')
                variants = [('legacy', '--preview-test-legacy', False), ('default', '--preview-test', True)]
                if args.all_variants:
                    variants += [('direct', '--preview-test-direct', True), ('latency', '--preview-test-low-latency', True)]
                cases.append((profile, 372 if profile == '4K60' else 192, [(n, [m, src], d) for n,m,d in variants]))
        for profile, expected, variants in cases:
            baseline = None
            for name, command, direct in variants:
                log = subprocess.check_output([str(exe), *command], cwd=root, text=True, timeout=120,
                                              creationflags=subprocess.CREATE_NO_WINDOW)
                clip = Path(command[1])
                if ('direct=true' if direct else 'direct=false') not in log or (name == 'default' and 'variant=6' not in log):
                    raise RuntimeError(log)
                frames = [tuple(map(int, t)) for t in re.findall(r'^Frame (\d+) (-?\d+) (\d+) (\d+) (\d+) (\d+)$', log, re.M)]
                if len(frames) != expected or any(f[0] != i for i, f in enumerate(frames)):
                    raise ValueError(f'Unexpected frame count/index: {profile}, {name}: {len(frames)}')
                if baseline is None:
                    baseline = frames
                differences = [i for i, (a, b) in enumerate(zip(baseline, frames)) if a != b]
                pts_difference = [i for i in differences if baseline[i][1] != frames[i][1]]
                bad |= bool(differences)
                result.append({'profile': profile, 'variant': name, 'clip_sha256': sha(clip), 'count': expected,
                               'mismatched_indices': differences, 'mismatched_pts_indices': pts_difference, 'frames': frames, 'log': log})
                print(profile, name, 'frames', len(frames), 'mismatch', len(differences), 'pts_mismatch', len(pts_difference), flush=True)
        args.out.write_text(json.dumps({'instrumented_exe_sha256': sha(exe), 'runs': result}, indent=2)+'\n')
    return int(bad)


if __name__ == '__main__':
    raise SystemExit(main())
