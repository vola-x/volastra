#!/usr/bin/env -S uv run --script
# /// script
# dependencies = ["pillow"]
# ///
"""Cuts a film the harness recorded (`{"film": "take.mkv"}`): puts the pointer on, moves in where the
script says `zoom`, and encodes it.

    cut.py take.mkv out.mp4 [--width 1920] [--fps 60] [--crf 18] [--jobs 6]

Reads take.film.json beside the film: where the pointer is on every frame, in logical pixels, and the zooms.
Every picture is cut from the film's own pixels (twice the logical size), so up to a zoom of 2 nothing is
enlarged at a width of 1920. Needs uv, which fetches Pillow, and ffmpeg.
"""
import argparse, json, pathlib, subprocess, tempfile
from concurrent.futures import ProcessPoolExecutor

from PIL import Image, ImageChops, ImageDraw, ImageFilter

# the arrow, its tip at 0, 0, in logical pixels at a zoom of 1
ARROW = [(0, 0), (0, 16.6), (3.8, 13.0), (6.3, 18.9), (9.1, 17.7), (6.6, 11.9), (11.8, 11.9)]
ARROW_SIZE = 1.35     # a film is shown small: a little larger than life
RIPPLE = .38          # seconds a click's ring lasts


def ease(t):
    t = min(1.0, max(0.0, t))
    return t * t * t * (10 + t * (6 * t - 15))


def framing(notes):
    """Each frame's crop: its left, top, width and height in the film's pixels."""
    (w, h), k = notes['size'], notes['scale']
    n = len(notes['pointer'])
    now = (w / 2, h / 2, 1.0)
    out, zooms, move = [], list(notes['zooms']), None
    for f in range(n):
        while zooms and zooms[0]['frame'] <= f:
            z = zooms.pop(0)
            at = z['at'] or [w / 2 / k, h / 2 / k]
            move = (now, (at[0] * k, at[1] * k, max(1.0, z['scale'])), f, z['ms'] / 1000 * notes['rate'])
        if move:
            a, b, start, long = move
            s = ease((f - start) / max(1, long))
            # the size changes by a ratio, so the move in looks even
            size = a[2] * (b[2] / a[2]) ** s
            now = (a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s, size)
        cw, ch = w / now[2], h / now[2]
        x = min(max(0, now[0] - cw / 2), w - cw)
        y = min(max(0, now[1] - ch / 2), h - ch)
        out.append((x, y, cw, ch))
    return out


def arrow(scale):
    """The arrow and its shadow at `scale` output pixels a logical one, and where its tip is in it."""
    s, pad = 4, 10 * scale
    size = (int((14 * scale + 2 * pad) * s), int((22 * scale + 2 * pad) * s))
    at = [((x * scale + pad) * s, (y * scale + pad) * s) for x, y in ARROW]
    mask = Image.new('L', size)
    ImageDraw.Draw(mask).polygon(at, fill=255)
    line = Image.new('L', size)
    d = ImageDraw.Draw(line)
    d.polygon(at, fill=255)
    d.line(at + at[:2], fill=255, width=max(1, round(2.2 * scale * s)), joint='curve')
    small = (size[0] // s, size[1] // s)
    mask, line = (m.resize(small, Image.LANCZOS) for m in (mask, line))
    shadow = ImageChops.offset(line, 0, round(1.5 * scale)).filter(ImageFilter.GaussianBlur(2.2 * scale))
    out = Image.new('RGBA', small, (0, 0, 0, 0))
    out.paste((0, 0, 0, 255), (0, 0), shadow.point(lambda v: int(v * .38)))
    out.alpha_composite(Image.merge('RGBA', [Image.new('L', small, 255)] * 3 + [line]))
    out.alpha_composite(Image.merge('RGBA', [Image.new('L', small, 18)] * 3 + [mask]))
    return out, pad


def part(job):
    film, notes, crops, first, last, out, opt = job
    (w, h), k, rate = notes['size'], notes['scale'], notes['rate']
    W = opt['width']
    H = round(W * h / w / 2) * 2
    # a film of a large screen is far larger than what is cut from it: ffmpeg makes it as small as the closest
    # crop of these frames allows as it reads it, which is most of the time and memory they took
    small, less = W / min(crops[f][2] for f in range(first, last)), []
    if small < .7:
        w2, h2 = round(w * small / 2) * 2, round(h * small / 2) * 2
        small, less = w2 / w, ['-vf', f'scale={w2}:{h2}:flags=area']
        w, h, k = w2, h2, k * small
        crops = {f: tuple(v * small for v in crops[f]) for f in range(first, last)}
    step = rate // opt['fps']
    presses = [f for f in range(1, len(notes['pointer']))
               if notes['pointer'][f][2] and not notes['pointer'][f - 1][2]]
    read = subprocess.Popen(
        ['ffmpeg', '-v', 'error', '-ss', f'{first / rate:.6f}', '-i', film, '-frames:v', str(last - first), *less,
         '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-'], stdout=subprocess.PIPE)
    write = subprocess.Popen(
        ['ffmpeg', '-v', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s', f'{W}x{H}',
         '-r', str(opt['fps']), '-i', '-', '-c:v', 'libx264rgb', '-preset', 'ultrafast', '-qp', '0', out],
        stdin=subprocess.PIPE)
    arrows, kept, same = {}, None, None
    for f in range(first, last):
        raw = read.stdout.read(w * h * 3)
        if len(raw) < w * h * 3:
            raise SystemExit(f'{film}: ends at frame {f}, its notes say {len(notes["pointer"])}')
        if f % step:
            continue
        crop = crops[f]
        if (raw, crop) != same:
            same = (raw, crop)
            x, y, cw, ch = crop
            kept = Image.frombuffer('RGB', (w, h), raw, 'raw', 'RGB', 0, 1).resize(
                (W, H), Image.LANCZOS, box=(x, y, x + cw, y + ch))
        shot = kept.copy()
        x, y, cw, ch = crop
        px, py, down = notes['pointer'][f]
        z = W / cw
        sx, sy = (px * k - x) * z, (py * k - y) * z
        # the pointer grows with a zoom, but by less than what is under it
        size = W / (w / k) * (w / cw) ** .6 * ARROW_SIZE
        for p in presses:
            age = (f - p) / rate
            if 0 <= age < RIPPLE:
                r, fade = (5 + 17 * ease(age / RIPPLE)) * size, 1 - age / RIPPLE
                s = 3
                box = int(r + 4 * size)
                ring = Image.new('L', (2 * box * s,) * 2)
                ImageDraw.Draw(ring).ellipse([(box - r) * s, (box - r) * s, (box + r) * s, (box + r) * s],
                                             fill=int(70 * fade), outline=int(200 * fade),
                                             width=round(1.6 * size * s))
                ring = ring.resize((2 * box,) * 2, Image.LANCZOS)
                at = notes['pointer'][p]
                shot.paste(tuple(opt['accent']), (round((at[0] * k - x) * z) - box, round((at[1] * k - y) * z) - box), ring)
        key = round(size * (.9 if down else 1), 2)
        if key not in arrows:
            arrows[key] = arrow(key)
        a, pad = arrows[key]
        shot.paste(a, (round(sx - pad), round(sy - pad)), a)
        write.stdin.write(shot.tobytes())
    write.stdin.close()
    read.stdout.close()
    read.terminate()
    if write.wait():
        raise SystemExit(f'{out}: ffmpeg failed')
    return out


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    p.add_argument('film'), p.add_argument('out')
    p.add_argument('--width', type=int, default=1920), p.add_argument('--fps', type=int, default=60)
    p.add_argument('--crf', type=int, default=18), p.add_argument('--jobs', type=int, default=6)
    p.add_argument('--accent', default='9e1b25', help="a click's ring, the theme's accent")
    a = p.parse_args()
    notes = json.loads(pathlib.Path(a.film).with_suffix('.film.json').read_text())
    crops, n = framing(notes), len(notes['pointer'])
    opt = {'width': a.width, 'fps': a.fps, 'accent': [int(a.accent[i:i + 2], 16) for i in (0, 2, 4)]}
    with tempfile.TemporaryDirectory(dir=pathlib.Path(a.out).resolve().parent) as tmp:
        each = -(-n // a.jobs)
        each += each % 2
        jobs = [(a.film, notes, crops, i, min(n, i + each), f'{tmp}/{i:06d}.mkv', opt) for i in range(0, n, each)]
        with ProcessPoolExecutor(a.jobs) as pool:
            parts = list(pool.map(part, jobs))
        lines = pathlib.Path(tmp, 'parts.txt')
        lines.write_text(''.join(f"file '{x}'\n" for x in parts))
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'concat', '-safe', '0', '-i', lines,
                        '-vf', 'scale=out_color_matrix=bt709:out_range=tv,format=yuv420p',
                        '-c:v', 'libx264', '-preset', 'slow', '-crf', str(a.crf), '-tune', 'animation',
                        '-colorspace', 'bt709', '-color_primaries', 'bt709', '-color_trc', 'bt709',
                        '-movflags', '+faststart', a.out], check=True)
    waits = sum(x[2] for x in notes['waits']) / notes['rate']
    print(f"{a.out}: {n / notes['rate']:.1f} s, {pathlib.Path(a.out).stat().st_size / 1e6:.1f} MB; "
          f"{waits:.1f} s of it waiting for the app; the window held {len(notes['holds'])} times, the longest "
          f"{max([x[1] for x in notes['holds']], default=0):.0f} ms")


if __name__ == '__main__':
    main()
