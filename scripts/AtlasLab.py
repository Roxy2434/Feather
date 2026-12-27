"""Offline fixture/planner for the single-patch Feather Atlas lab. No playback runtime."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess as sp

import numpy as np

W, H, FPS, N = 3840, 2160, 60, 360
PATCH = (1024, 512, 640, 384)
GUARD = 32
ENC = ['-c:v', 'libx264', '-preset', 'ultrafast', '-threads:v', '4', '-profile:v', 'high',
       '-x264-params', '8x8dct=1:cabac=1:scenecut=0:colorprim=bt709:transfer=bt709:colormatrix=bt709', '-g', '120', '-bf', '2', '-qp', '12',
       '-pix_fmt', 'yuv420p', '-colorspace', 'bt709', '-color_primaries', 'bt709',
       '-color_trc', 'bt709', '-color_range', 'tv', '-video_track_timescale', '60000', '-an']
FF = ['ffmpeg', '-nostdin', '-hide_banner', '-loglevel', 'error']


def generate(path, pan):
    if pan:
        sp.run([*FF, '-y', '-filter_threads', '2', '-f', 'lavfi', '-i', 'testsrc2=size=4096x2160:rate=60',
                '-vf', "crop=3840:2160:'mod(n*8,256)':0", '-frames:v', str(N), *ENC, str(path)], check=True)
        return
    x = '1120+mod(n*6,352)'
    y = '608+mod(n*4,160)'
    bg = f'color=black:size={W}x{H}:rate={FPS},drawbox=x=64:y=64:w=512:h=256:color=white:t=fill'
    fg = f'color=white:size=128x64:rate={FPS},drawbox=x=8:y=8:w=112:h=48:color=red:t=fill'
    sp.run([*FF, '-y', '-filter_complex_threads', '2', '-f', 'lavfi', '-i', bg, '-f', 'lavfi', '-i', fg,
            '-filter_complex', f"[0:v][1:v]overlay=x='{x}':y='{y}'", '-frames:v', str(N), *ENC, str(path)], check=True)


def probe(path):
    args = ['ffprobe', '-v', 'error', '-select_streams', 'v:0', '-show_streams', '-show_frames', '-of', 'json', str(path)]
    report = json.loads(sp.check_output(args))
    stream, = report['streams']
    frames = report['frames']
    pts = [int(f['best_effort_timestamp']) for f in frames]
    if stream['time_base'] != '1/60000' or pts != list(range(0, N * 1000, 1000)):
        raise ValueError('Expected a complete 360-frame CFR60 timeline')
    fields = ('pix_fmt', 'color_space', 'color_range', 'color_primaries', 'color_transfer')
    if tuple(stream.get(key) for key in fields) != ('yuv420p', 'bt709', 'tv', 'bt709', 'bt709'):
        raise ValueError('Expected limited SDR 8-bit 4:2:0')
    return stream, pts


def inspect(path):
    stream, pts = probe(path)
    if (stream['width'], stream['height']) != (W, H):
        raise ValueError('Expected source at 3840x2160')
    size = W * H * 3 // 2
    mask = [np.zeros((H // r, W // r), bool) for r in (1, 2, 2)]
    with sp.Popen([*FF, '-threads', '4', '-i', str(path), '-map', '0:v:0', '-fps_mode', 'passthrough',
                   '-pix_fmt', 'yuv420p', '-f', 'rawvideo', '-threads:v', '2', '-'], stdout=sp.PIPE) as proc:
        try:
            for i in range(N):
                raw = proc.stdout.read(size)
                if len(raw) != size:
                    raise ValueError(f'Truncated decoded frame {i}')
                v = np.frombuffer(raw, np.uint8)
                planes = [a.reshape(shape.shape) for a, shape in zip(np.split(v, [W * H, W * H * 5 // 4]), mask)]
                if i == 0:
                    poster = planes
                else:
                    for dst, plane, ref in zip(mask, planes, poster):
                        np.logical_or(dst, plane != ref, out=dst)
            if proc.stdout.read(1) or proc.wait():
                raise ValueError('Unexpected extra decoded frames or decode failure')
        finally:
            if proc.poll() is None:
                proc.kill()
    box = [W, H, 0, 0]
    counts = []
    for r, m in zip((1, 2, 2), mask):
        rows = np.flatnonzero(m.any(axis=1)); cols = np.flatnonzero(m.any(axis=0))
        counts.append(int(m.sum()))
        if rows.size:
            box = [min(box[0], int(cols[0])*r), min(box[1], int(rows[0])*r),
                   max(box[2], (int(cols[-1])+1)*r), max(box[3], (int(rows[-1])+1)*r)]
    x, y, w, h = PATCH
    eligible = any(counts) and x+GUARD <= box[0] and y+GUARD <= box[1] and box[2] <= x+w-GUARD and box[3] <= y+h-GUARD
    return dict(eligible=eligible, decoded_frames=N, change_bbox_xyxy=box if any(counts) else None,
                changed_plane_samples=counts, pts=pts, timebase=stream['time_base'])


def sha(path):
    with path.open('rb') as f:
        return hashlib.file_digest(f, 'sha256').hexdigest()


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument('directory', type=Path)
    ap.add_argument('--reuse', action='store_true', help='reuse existing source fixtures')
    args = ap.parse_args()
    d = args.directory.resolve()
    d.mkdir(parents=True, exist_ok=True)
    report = {'patch_xywh': PATCH, 'guard': GUARD, 'patch_area_ratio': PATCH[2]*PATCH[3]/(W*H), 'inputs': {}}
    atlas, poster = d/'Atlas patch.mp4', d/'Atlas poster.bgra'
    atlas.unlink(missing_ok=True)
    poster.unlink(missing_ok=True)
    for name in ('Sparse', 'Pan'):
        source = d/f'Atlas {name}.mp4'
        if not args.reuse or not source.exists():
            generate(source, name == 'Pan')
        info = inspect(source)
        info['source_sha256'] = sha(source)
        info['decision'] = 'candidate' if info['eligible'] and name == 'Sparse' else 'original'
        report['inputs'][name] = info
        print(name, info['decision'], info['change_bbox_xyxy'], flush=True)
    sparse = report['inputs']['Sparse']
    if sparse['decision'] == 'candidate':
        src = d/'Atlas Sparse.mp4'
        x,y,w,h = PATCH
        sp.run([*FF, '-y', '-threads', '4', '-i', str(src), '-vf', f'crop={w}:{h}:{x}:{y}', *ENC, str(atlas)], check=True)
        stream, pts = probe(atlas)
        if (stream['width'], stream['height']) != (w,h) or pts != sparse['pts']:
            raise ValueError('Atlas geometry or timeline mismatch')
        sp.run([*FF, '-y', '-threads', '4', '-i', str(src), '-vf', 'scale=in_color_matrix=bt709:in_range=tv:out_range=full,format=bgra',
                '-frames:v', '1', '-threads:v', '2', '-f', 'rawvideo', str(poster)], check=True)
        if poster.stat().st_size != W*H*4:
            raise ValueError('Invalid poster size')
        sparse.update(atlas_sha256=sha(atlas), poster_sha256=sha(poster))
    (d/'atlas-plan.json').write_text(json.dumps(report, indent=2)+'\n', encoding='utf-8')
    if not sparse['eligible'] or report['inputs']['Pan']['eligible']:
        raise SystemExit('Fixture controls did not meet the expected gates')


if __name__ == '__main__':
    main()
