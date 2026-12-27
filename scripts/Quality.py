"""Read-back parity for Feather's native single-frame D3D11 probe. Windows/Python 3.11+."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

import numpy as np


HOOK = '''    let bytes = pixels.pitch.to_u64() * h.to_u64()
    let file = Gpu.quality_file(c"readback.bgra", 0x40000000, 0, 0, 2, 0x80, 0)
    if file == 0xffffffffffffffff { return error("quality CreateFileA", -1)? }
    defer { let _ = feather.win.Api.close_handle(file) }
    let wrote = feather.com.Word { value: 0 }
    if Gpu.quality_write(file, pixels.data, bytes.to_u32(), mut wrote, 0) == 0 || wrote.value.to_u64() != bytes { return error("quality WriteFile", -1)? }
'''
SIGNATURES = '''    fn quality_file(path: std.ffi.CStr, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64 = "CreateFileA"
    fn quality_write(handle: u64, buffer: u64, bytes: u32, mut written: feather.com.Word, overlapped: u64) -> i32 = "WriteFile"
'''


def once(text, old, new):
    if text.count(old) != 1:
        raise ValueError(f"Missing or ambiguous hook: {old}")
    return text.replace(old, new, 1)


def sha(path):
    with open(path, 'rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def instrument(project, stage, toolchain):
    stage.mkdir()
    for p in project.glob('*.blood'):
        shutil.copyfile(p, stage / p.name)
    module = stage / 'render.blood'
    s = module.read_text(encoding='utf-8')
    s = once(s, 'pub extern service Gpu {\n', 'pub extern service Gpu {\n' + SIGNATURES)
    s = once(s, '    let first = pixel(', HOOK + '    let first = pixel(')
    module.write_text(s, encoding='utf-8')
    package = stage / 'package.blood'
    s = package.read_text(encoding='utf-8')
    package.write_text(once(s, 'symbols: [', 'symbols: ["CreateFileA", "WriteFile",'), encoding='utf-8')
    exe = stage / 'FeatherQuality.exe'
    setup = str(toolchain / 'Use-Blood.ps1').replace("'", "''")
    build = ("$ErrorActionPreference='Stop'; "
             f"& '{setup}'; "
             "$env:BLOOD_DB=(Join-Path (Split-Path -Parent (Get-Location).Path) 'db'); "
             "blood build --release -o FeatherQuality.exe; exit $LASTEXITCODE")
    subprocess.run(['powershell.exe', '-NoProfile', '-Command', build], cwd=stage, check=True)
    return exe


def references(clip, w, h, scaler='bilinear', count=5):
    path = shutil.which('ffmpeg')
    transform = f'scale=in_color_matrix=bt709:in_range=limited:out_range=full:flags={scaler}+accurate_rnd,format=bgra'
    data = subprocess.check_output([path, '-hide_banner', '-loglevel', 'error', '-threads', '2', '-i', str(clip),
                                    '-map', '0:v:0', '-filter_threads', '2', '-vf', transform, '-frames:v', str(count),
                                    '-f', 'rawvideo', '-pix_fmt', 'bgra', 'pipe:1'])
    return np.frombuffer(data, dtype=np.uint8).reshape(-1, h, w, 4)


def compare(exe, stage, clip):
    result = subprocess.run([str(exe), '--probe', str(clip)], cwd=stage, capture_output=True, text=True,
                            creationflags=subprocess.CREATE_NO_WINDOW)
    if result.returncode not in (0, 24):
        raise RuntimeError(result.stdout + result.stderr)
    hrd = re.search(r'Video Processor readback: (\d+)x(\d+), pitch=(\d+)', result.stdout)
    pts = re.search(r'timestamp_100ns=(-?\d+)', result.stdout)
    if not hrd or not pts:
        raise RuntimeError('Missing readback description or timestamp')
    w, h, pitch = map(int, hrd.groups())
    output = np.fromfile(stage / 'readback.bgra', dtype=np.uint8).reshape(h, pitch)[:, :w * 4].reshape(h, w, 4)
    refs = references(clip, w, h)
    # Media Foundation may report a shifted PTS for the same content in an MP4
    # with B-frames. Match content across the first 5 FFmpeg presentation-order frames.
    image = output[:, :, :3].astype(np.int16)
    candidate_mae = [float(np.abs(image[::4, ::4] - ref[::4, ::4, :3]).mean()) for ref in refs]
    index = int(np.argmin(candidate_mae))
    ref = refs[index, :, :, :3]
    error = np.abs(image - ref)
    mse = float(np.square(error.astype(np.float32)).mean(dtype=np.float64))
    max_ch = error.max(axis=2)
    histogram = np.bincount(max_ch.reshape(-1), minlength=256)
    p95 = int(np.searchsorted(histogram.cumsum(), int(np.ceil(w * h * .95))))
    # Label a pixel edge-adjacent if any of four cardinal neighbors two pixels
    # away differs by > 8 in a reference color channel; image borders are edges.
    edge = np.ones((h, w), dtype=bool)
    center = ref[2:-2, 2:-2].astype(np.int16)
    differs = np.zeros((h - 4, w - 4), dtype=bool)
    for neighbor in (ref[:-4, 2:-2], ref[4:, 2:-2], ref[2:-2, :-4], ref[2:-2, 4:]):
        differs |= (np.abs(center - neighbor).max(axis=2) > 8)
    edge[2:-2, 2:-2] = differs
    high_error = max_ch > 8
    edge_share = float(100 * edge[high_error].mean()) if high_error.any() else None
    nearest = references(clip, w, h, 'neighbor', index + 1)[index, :, :, :3]
    error_nearest = np.abs(image - nearest)
    return {'clip': clip.name, 'clip_sha256': sha(clip), 'width': w, 'height': h, 'pitch': pitch,
            'mf_timestamp_100ns': int(pts[1]), 'ffmpeg_candidate_subsample_mae': candidate_mae,
            'ffmpeg_matched_frame_zero_based': index, 'rgb_psnr_db': float(10 * np.log10(255 * 255 / mse)) if mse else None,
            'bgr_channel_mae': [float(n) for n in error.mean(axis=(0, 1))],
            'rgb_mae': float(error.mean()), 'pixel_max_channel_error_p95': p95,
            'rgb_mae_nearest_reference': float(error_nearest.mean()),
            'rgb_mae_non_edge_bilinear_reference': float(error[~edge].mean()),
            'high_error_pixels_on_edges_percent': edge_share,
            'reference_edge_pixels_percent': float(100 * edge.mean()),
            'pixel_percent_with_max_channel_error_gt_8': float(100 * np.count_nonzero(max_ch > 8) / max_ch.size),
            'alpha_255_percent': float(100 * (output[:, :, 3] == 255).mean()), 'probe_output': result.stdout.strip()}


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('corpus', type=Path)
    cli.add_argument('--toolchain', type=Path, default=Path(r'D:\project\blood-tools'))
    cli.add_argument('--out', type=Path, required=True)
    args = cli.parse_args()
    corpus = args.corpus.resolve(strict=True)
    project = Path(__file__).resolve().parents[1]
    report = {'reference': 'FFmpeg software decode of same H.264 clip; BT.709 limited to full-range BGRA (bilinear chroma)',
              'scope': 'first frame offscreen GPU readback; instrumented copy of probe, no display quality claim',
              'ffmpeg_version': subprocess.check_output(['ffmpeg', '-version'], text=True).splitlines()[0]}
    with tempfile.TemporaryDirectory(prefix='feather-quality-') as directory:
        stage = Path(directory) / 'source'
        exe = instrument(project, stage, args.toolchain.resolve(strict=True))
        report['instrumented_exe_sha256'] = sha(exe)
        report['source_render_sha256'] = sha(project / 'render.blood')
        report['profiles'] = [compare(exe, stage, corpus / f'Feather {item}.mp4') for item in ('720p30', '4K30', '4K60')]
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    for r in report['profiles']:
        print(r['clip'], 'PSNR dB:', round(r['rgb_psnr_db'], 3) if r['rgb_psnr_db'] is not None else 'identical',
              'RGB MAE:', round(r['rgb_mae'], 3), 'P95 max-channel:', r['pixel_max_channel_error_p95'],
              '% > 8:', round(r['pixel_percent_with_max_channel_error_gt_8'], 3), 'reference frame', r['ffmpeg_matched_frame_zero_based'])


if __name__ == '__main__':
    main()
