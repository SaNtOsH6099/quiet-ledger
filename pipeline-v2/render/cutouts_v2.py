#!/usr/bin/env python3
"""2D cutout-layer compositor for the Echoes v2 GitHub pipeline (2026-12-11).

Renders one segment on the runner: a base still (optional Ken Burns
zoom/centre move, PIL crop) plus alpha cutout layers animated by
eased keyframes, plus an optional ALL-CAPS text overlay. This is the
mechanism for the cutout method (slide / pop / shake / jump /
state-swap / scale punch) since generated clips are blocked; SFX are
mixed by echoes_assemble_v2.py from a staged sfx.wav whose events land
on the same keyword frames the keyframes use.

Segment spec (in segment_map.json, alongside file/start/end):
  "kenburns": {"zoom0","zoom1","cx0","cy0","cx1","cy1"}   (optional)
  "cutouts": [ {
      "file": "tic-tac-white.png",          (in segments dir)
      "shadow": true,                        (optional soft shadow)
      "keyframes": [ {"t": 0.22, "x": 540, "y": 760, "scale": 0.0,
                      "alpha": 0, "rot": 0, "ease": "out"},
                     {"t": 0.40, "x": 540, "y": 760, "scale": 1.0,
                      "alpha": 255, "rot": 0} ]
  } ]
  Keyframe t is seconds from segment start; x/y are the layer centre
  in 1080x1920 output pixels; scale is relative to the PNG's native
  size; alpha 0-255; rot degrees clockwise. Between keyframes values
  interpolate with the DESTINATION keyframe's ease ("linear", "in",
  "out", "inout", "step" — step holds the previous value until the
  keyframe instant, which is how a state-swap lands frame-exact).
  Before the first / after the last keyframe the value holds.
  "text": {"text": "14 NOVEMBER 2004", "t0": 0.0, "t1": 3.5,
           "y": 150, "size": 64, "color": [255,255,255]}  (optional;
           list of such dicts also accepted)

Rules carried from the pipeline: NO fps filter (ffmpeg 6.1.1 drops
the last frame under fps=24 — rate pinned by -r 24 output), SAR
pinned 1:1 with setsar=1, frame count pinned with -frames:v.
PIL is imported lazily so spec validation never needs it.
"""
import subprocess

OUT_W, OUT_H = 1080, 1920
FPS = 24
CRF = 18
EASES = ("linear", "in", "out", "inout", "step")
KF_KEYS = ("t", "x", "y", "scale", "alpha", "rot")


def _ease(name, u):
    if name == "step":
        return 0.0
    if name == "in":
        return u * u
    if name == "out":
        return 1 - (1 - u) ** 2
    if name == "inout":
        return u * u * (3 - 2 * u)
    return u


def validate_cutouts_spec(cutouts):
    """Validate the cutouts list; return normalised layers. Raises ValueError."""
    if not isinstance(cutouts, list) or not cutouts:
        raise ValueError("cutouts must be a non-empty list")
    layers = []
    for li, layer in enumerate(cutouts):
        if not isinstance(layer, dict) or "file" not in layer:
            raise ValueError(f"cutout layer {li}: needs a 'file'")
        kfs = layer.get("keyframes")
        if not isinstance(kfs, list) or not kfs:
            raise ValueError(f"cutout layer {li} ({layer['file']}): "
                             "needs non-empty 'keyframes'")
        norm = []
        last_t = -1.0
        for ki, kf in enumerate(kfs):
            if not isinstance(kf, dict):
                raise ValueError(f"layer {li} keyframe {ki}: not a dict")
            vals = {"t": float(kf["t"]), "x": float(kf.get("x", OUT_W / 2)),
                    "y": float(kf.get("y", OUT_H / 2)),
                    "scale": float(kf.get("scale", 1.0)),
                    "alpha": float(kf.get("alpha", 255)),
                    "rot": float(kf.get("rot", 0.0)),
                    "ease": kf.get("ease", "inout")}
            if vals["ease"] not in EASES:
                raise ValueError(f"layer {li} keyframe {ki}: ease "
                                 f"{vals['ease']!r} not in {EASES}")
            if vals["t"] < last_t:
                raise ValueError(f"layer {li}: keyframes out of order "
                                 f"at {ki} (t={vals['t']} after {last_t})")
            if not 0 <= vals["alpha"] <= 255:
                raise ValueError(f"layer {li} keyframe {ki}: alpha "
                                 f"{vals['alpha']} outside [0,255]")
            if vals["scale"] < 0:
                raise ValueError(f"layer {li} keyframe {ki}: negative scale")
            last_t = vals["t"]
            norm.append(vals)
        layers.append({"file": layer["file"],
                       "shadow": bool(layer.get("shadow", True)),
                       "keyframes": norm})
    return layers


def _sample(kfs, t):
    if t <= kfs[0]["t"]:
        return kfs[0]
    if t >= kfs[-1]["t"]:
        return kfs[-1]
    for a, b in zip(kfs, kfs[1:]):
        if a["t"] <= t < b["t"]:
            u = (t - a["t"]) / max(b["t"] - a["t"], 1e-9)
            e = _ease(b["ease"], u)
            return {k: a[k] + (b[k] - a[k]) * e for k in KF_KEYS}
    return kfs[-1]


def _base_frame(Image, base, zoom, cx, cy):
    """Cover-crop the base still to 1080x1920 at zoom around centre."""
    bw, bh = base.size
    s = min(bw / OUT_W, bh / OUT_H) / zoom
    cw, ch = OUT_W * s, OUT_H * s
    x0 = min(max(cx * bw - cw / 2, 0), bw - cw)
    y0 = min(max(cy * bh - ch / 2, 0), bh - ch)
    return base.crop((round(x0), round(y0), round(x0 + cw), round(y0 + ch))
                     ).resize((OUT_W, OUT_H), Image.LANCZOS)


def render_cutout_segment(base_path, layers, segments_dir, out, dur,
                          kenburns=None, text=None):
    """Render one segment mp4: base still + cutout layers + text."""
    import os
    from PIL import Image, ImageDraw, ImageFilter, ImageFont
    nframes = max(1, round(dur * FPS))
    base = Image.open(base_path).convert("RGB")
    layer_imgs = []
    for layer in layers:
        p = os.path.join(segments_dir, layer["file"])
        if not os.path.exists(p):
            raise SystemExit(f"cutout file not found: {p}")
        layer_imgs.append(Image.open(p).convert("RGBA"))
    texts = []
    if text:
        texts = text if isinstance(text, list) else [text]
    cmd = ["ffmpeg", "-y", "-v", "error",
           "-f", "rawvideo", "-pix_fmt", "rgb24",
           "-s", f"{OUT_W}x{OUT_H}", "-r", str(FPS), "-i", "-",
           "-frames:v", str(nframes),
           "-vf", "setsar=1,format=yuv420p",
           "-r", str(FPS), "-an",
           "-c:v", "libx264", "-crf", str(CRF), "-preset", "medium", out]
    proc = subprocess.Popen(cmd, stdin=subprocess.PIPE)
    try:
        for f in range(nframes):
            t = f / FPS
            u = f / max(nframes - 1, 1)
            if kenburns:
                zoom = kenburns["zoom0"] + (kenburns["zoom1"] - kenburns["zoom0"]) * u
                cx = kenburns["cx0"] + (kenburns["cx1"] - kenburns["cx0"]) * u
                cy = kenburns["cy0"] + (kenburns["cy1"] - kenburns["cy0"]) * u
            else:
                zoom, cx, cy = 1.0, 0.5, 0.5
            frame = _base_frame(Image, base, zoom, cx, cy).convert("RGBA")
            for layer, img in zip(layers, layer_imgs):
                v = _sample(layer["keyframes"], t)
                if v["alpha"] <= 0 or v["scale"] <= 0.001:
                    continue
                w = max(1, round(img.width * v["scale"]))
                h = max(1, round(img.height * v["scale"]))
                spr = img.resize((w, h), Image.LANCZOS)
                if abs(v["rot"]) > 0.01:
                    spr = spr.rotate(-v["rot"], expand=True,
                                     resample=Image.BICUBIC)
                if v["alpha"] < 255:
                    a = spr.getchannel("A").point(
                        lambda p: int(p * v["alpha"] / 255))
                    spr.putalpha(a)
                x = round(v["x"] - spr.width / 2)
                y = round(v["y"] - spr.height / 2)
                if layer["shadow"]:
                    # Blur the alpha MASK only, then composite black
                    # through it — blurring an RGBA black layer lets
                    # Pillow bleed RGB and the shadow renders light
                    # (runner mini-test 48835225307).
                    mask = spr.getchannel("A").point(
                        lambda p: int(p * 0.35)).filter(
                        ImageFilter.GaussianBlur(12))
                    sh = Image.new("RGBA", spr.size, (0, 0, 0, 255))
                    sh.putalpha(mask)
                    frame.alpha_composite(sh, (x + 14, y + 22))
                frame.alpha_composite(spr, (x, y))
            for tx in texts:
                if tx.get("t0", 0) <= t < tx.get("t1", dur):
                    d = ImageDraw.Draw(frame)
                    font = ImageFont.load_default(size=int(tx.get("size", 64)))
                    s = tx["text"]
                    bb = d.textbbox((0, 0), s, font=font, stroke_width=3)
                    d.text(((OUT_W - (bb[2] - bb[0])) / 2 - bb[0],
                            tx.get("y", 150)), s, font=font,
                           fill=tuple(tx.get("color", [255, 255, 255])) + (255,),
                           stroke_width=3, stroke_fill=(0, 0, 0, 255))
            proc.stdin.write(frame.convert("RGB").tobytes())
    finally:
        proc.stdin.close()
    if proc.wait() != 0:
        raise SystemExit(f"cutout segment encode failed for {out}")
    return out
