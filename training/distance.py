"""Trains the model that says how far away everything in a picture is: python/sensation/distance.onnx.

A big model measures many photographs, and a small one learns to do the same, so fast that a phone can do it several times in
a second. Three steps, each of them with a folder or a file that the next one takes:

    python distance.py measure photos/ measured/photos --code Depth-Anything-3 --weights model.safetensors
    python distance.py train first.pt measured/photos measured/walks:4
    python distance.py train small.pt measured/photos measured/rooms measured/walks:6 --begin first.pt --close --steps 30000 --rate 2e-4
    python distance.py export small.pt ../python/sensation/distance.onnx

The second training goes on where the first one ended, with more rooms, and shows smaller parts of the pictures: that looks like
standing close to a wall or a cupboard, which photographs seldom show, and which is how people see their own home.

NOTICE.md tells where the photographs, the big model and the first weights of the small one come from. This needs PyTorch, timm,
OpenCV and onnx, and a graphics card with 8 GB. On a GeForce RTX 3090 the big model measures 25 photographs in a second, and the
trainings take less than four hours.

Nobody tells the model with which lens a picture was made. So it does not learn metres, but how many metres one point of the
picture covers at that distance, as a logarithm. That times the focal length in points is the distance, for every lens.
"""

import argparse
import json
import math
import os
import random
import sys
import threading
import time
import types
import zipfile
from collections import Counter, deque
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import cv2
import numpy as np
import torch
import torch.nn as nn
import torch.nn.functional as F

ENCODER = "mobilenetv4_conv_medium.e250_r384_in12k_ft_in1k"
BIG = 504  # points on the long side of what the big model sees
SKY = 65535  # stored distances are (logarithm + 9) * 4000, 0 is unknown
USUAL = 0.77  # focal length of a usual camera, as a part of the long side. Only to know what counts as near

# How often a picture is used whose middle is nearer than so many metres. At home every third look ends within 80 cm, and photographs
# seldom show that. But a coin or mountains say little about a way.
USE = [(0.2, 0.1), (0.35, 0.5), (0.8, 2.0), (1.5, 1.6), (3, 1.2), (40, 1.0), (math.inf, 0.25)]

# Height and width of what the small model sees. Phones are upright most of the time. The first part goes faster with small ones.
FORMS = [(384, 288)] * 5 + [(288, 384)] * 3 + [(320, 320), (384, 224), (224, 384), (320, 256), (256, 320), (256, 192), (448, 336), (384, 384)]
SMALL = [(256, 192)] * 5 + [(192, 256)] * 3 + [(224, 224), (256, 160), (160, 256), (256, 256)]


# ---- The small model ----


def conv(a, b, size=1, groups=1, act=True):
    parts = [nn.Conv2d(a, b, size, 1, size // 2, groups=groups, bias=False), nn.BatchNorm2d(b)]
    return nn.Sequential(*parts, nn.ReLU(True)) if act else nn.Sequential(*parts)


class Block(nn.Module):
    """Wide in the middle, with one cheap look at the neighbours, as in the encoder."""

    def __init__(self, c, size):
        super().__init__()
        self.f = nn.Sequential(conv(c, c, size, groups=c, act=False), conv(c, 2 * c), conv(2 * c, c, act=False))

    def forward(self, x):
        return x + self.f(x)


class Whole(nn.Module):
    """Every part of the picture looks at all others: the size of a room is not visible in one corner of it."""

    def __init__(self, c, heads=4):
        super().__init__()
        self.place = nn.Conv2d(c, c, 3, 1, 1, groups=c)
        self.n1, self.n2 = nn.LayerNorm(c), nn.LayerNorm(c)
        self.qkv, self.out = nn.Linear(c, 3 * c), nn.Linear(c, c)
        self.mlp = nn.Sequential(nn.Linear(c, 2 * c), nn.ReLU(True), nn.Linear(2 * c, c))
        self.heads = heads

    def forward(self, x):
        b, c, h, w = x.shape
        x = (x + self.place(x)).flatten(2).transpose(1, 2)
        q, k, v = self.qkv(self.n1(x)).reshape(b, h * w, 3, self.heads, c // self.heads).permute(2, 0, 3, 1, 4).unbind(0)
        x = x + self.out(F.scaled_dot_product_attention(q, k, v).transpose(1, 2).reshape(b, h * w, c))
        x = x + self.mlp(self.n2(x))
        return x.transpose(1, 2).reshape(b, c, h, w)


class Small(nn.Module):
    """Takes pictures from 0 to 1 with sides in steps of 32 points. The answer has half their size."""

    def __init__(self, widths=(24, 48, 80, 128, 192), pretrained=True):
        import timm

        super().__init__()
        self.encoder = timm.create_model(ENCODER, pretrained=pretrained, features_only=True, out_indices=(0, 1, 2, 3, 4))
        self.side = nn.ModuleList([conv(c, w) for c, w in zip(self.encoder.feature_info.channels(), widths)])
        self.whole = nn.Sequential(*[Whole(widths[4]) for _ in range(3)])
        self.down = nn.ModuleList([conv(widths[i + 1], widths[i]) for i in range(4)])
        self.mix = nn.ModuleList([nn.Sequential(*[Block(widths[i], 5 if i else 3) for _ in range((1, 1, 2, 2)[i])]) for i in range(4)])
        self.last = nn.Sequential(nn.Conv2d(widths[0], widths[0], 3, 1, 1), nn.ReLU(True), nn.Conv2d(widths[0], 1, 1))
        nn.init.constant_(self.last[-1].bias, -4.5)
        for name in ("mean", "std"):
            self.register_buffer(name, torch.tensor(self.encoder.default_cfg[name]).view(1, 3, 1, 1))

    def forward(self, x):
        f = [side(v) for side, v in zip(self.side, self.encoder((x - self.mean) / self.std))]
        y = self.whole(f[4])
        for i in (3, 2, 1, 0):
            y = self.mix[i](F.interpolate(self.down[i](y), size=f[i].shape[-2:], mode="bilinear", align_corners=False) + f[i])
        return self.last(y)[:, 0].clamp(max=2.0)  # that is the sky, for every lens


# ---- 1. The big model measures the photographs ----


class Big(nn.Module):
    """The model for distances of Depth Anything 3. Its numbers are metres for a focal length of 300 points."""

    def __init__(self, code, weights):
        from safetensors.torch import load_file

        super().__init__()
        sys.path.insert(0, str(Path(code) / "src"))
        sys.modules.setdefault("depth_anything_3.api", types.ModuleType("depth_anything_3.api"))  # nobody needs its parts here
        from depth_anything_3.model.dinov2.dinov2 import DinoV2
        from depth_anything_3.model.dpt import DPT

        self.backbone = DinoV2(name="vitl", out_layers=[4, 11, 17, 23], alt_start=-1, qknorm_start=-1, rope_start=-1, cat_token=False)
        self.head = DPT(dim_in=1024, output_dim=1, features=256, out_channels=[256, 512, 1024, 1024])
        missing, _ = self.load_state_dict({k.removeprefix("model."): v for k, v in load_file(weights).items()}, strict=False)
        assert not missing, missing[:5]
        self.register_buffer("mean", torch.tensor((0.485, 0.456, 0.406)).view(1, 3, 1, 1), persistent=False)
        self.register_buffer("std", torch.tensor((0.229, 0.224, 0.225)).view(1, 3, 1, 1), persistent=False)

    @torch.inference_mode()
    def forward(self, x):
        """Pictures from 0 to 1 with sides in steps of 14 points. Returns how much one point covers, and where the sky is."""
        with torch.autocast("cuda", dtype=torch.float16):
            seen, _ = self.backbone(((x - self.mean) / self.std)[:, None], cam_token=None, export_feat_layers=[], ref_view_strategy="first")
        seen = [tuple(p.float() if torch.is_tensor(p) else p for p in s) if isinstance(s, (tuple, list)) else s.float() for s in seen]
        out = self.head(seen, *x.shape[-2:], patch_start_idx=0)
        return (out["depth"][:, 0].float() / 300).clamp_min(1e-6).log(), out["sky"][:, 0] > 0.3


def found(source):
    """Every picture in a folder or in a zip file. An .npz file has a picture as `jpg`, metres that a sensor has measured for it
    as `depth`, and the focal length in points as `fx`."""
    if zipfile.is_zipfile(source):
        z, lock = zipfile.ZipFile(source), threading.Lock()

        def read(name):
            with lock:
                return cv2.imdecode(np.frombuffer(z.read(name), np.uint8), cv2.IMREAD_COLOR), None

        return [lambda n=n: read(n) for n in z.namelist() if n.lower().endswith((".jpg", ".jpeg", ".png"))]

    def measured(file):
        a = np.load(file)
        p, d = cv2.imdecode(a["jpg"], cv2.IMREAD_COLOR), a["depth"].astype(np.float32)
        return p, (np.where(np.isfinite(d) & (d > 0.2) & (d < 40), d, np.nan), float(a["fx"]) / p.shape[1])

    files = sorted(f for f in Path(source).rglob("*") if f.suffix.lower() in (".jpg", ".jpeg", ".png", ".npz"))
    return [(lambda f=f: measured(f)) if f.suffix == ".npz" else (lambda f=f: (cv2.imread(str(f)), None)) for f in files]


def ready(read):
    """The picture as it is stored, what the big model sees, and what a sensor has measured. None if nobody can use it."""
    try:
        p, sensor = read()
    except Exception as e:
        return print("left out:", e)
    if p is None or min(p.shape[:2]) < 200 or max(p.shape[:2]) > 2.4 * min(p.shape[:2]):
        return None
    if max(p.shape[:2]) > 640:
        p = cv2.resize(p, None, fx=640 / max(p.shape[:2]), fy=640 / max(p.shape[:2]), interpolation=cv2.INTER_AREA)
    high, wide = (round(s * BIG / max(p.shape[:2]) / 14) * 14 for s in p.shape[:2])
    seen = cv2.cvtColor(cv2.resize(p, (wide, high), interpolation=cv2.INTER_AREA), cv2.COLOR_BGR2RGB)
    return cv2.imencode(".jpg", p, [cv2.IMWRITE_JPEG_QUALITY, 92])[1].tobytes(), seen, sensor


def sized(covers, sky, sensor):
    """The sensor gives the size of everything, and the big model its form. None if they do not fit together."""
    high, wide = covers.shape
    metres, focal = sensor
    m = torch.from_numpy(cv2.resize(metres, (wide, high), interpolation=cv2.INTER_NEAREST)).to(covers.device)
    ok = torch.isfinite(m) & ~sky & (m < 15)
    off = ((m / (focal * wide)).log() - covers)[ok]
    if ok.sum() < 3000 or not 0.55 < off.median().exp() < 1.8 or (off - off.median()).abs().median() > 0.12:
        return None
    return covers + off.median()


def measure(a):
    cv2.setNumThreads(1)
    big, todo, rows, begin = Big(a.code, a.weights).cuda().eval(), found(a.photos), [], time.time()
    out = Path(a.out)
    out.parent.mkdir(parents=True, exist_ok=True)
    with ThreadPoolExecutor(10) as threads, open(out.with_suffix(".bin"), "wb") as file:

        def flush(group):
            x = torch.from_numpy(np.stack([g[1] for g in group])).cuda().permute(0, 3, 1, 2).float() / 255
            for (jpg, _, sensor), covers, sky in zip(group, *big(x)):
                covers = covers if sensor is None else sized(covers, sky, sensor)
                if covers is None:
                    continue
                q = ((covers + 9) * 4000).round().clamp(1, 65000)
                q[sky] = SKY
                q = q[::2, ::2].cpu().numpy().astype(np.uint16)
                near = q[q != SKY]
                middle = math.exp(np.median(near) / 4000 - 9) * USUAL * BIG if len(near) > 0.05 * q.size else 99.0
                jpg += b"\0" * (len(jpg) % 2)
                rows.append((file.tell(), len(jpg), *q.shape, round(middle, 3)))
                file.write(jpg + q.tobytes())

        wait = {}  # pictures of one form go together
        for at in range(0, len(todo), 400):
            for r in filter(None, threads.map(ready, todo[at : at + 400])):
                group = wait.setdefault(r[1].shape, [])
                group.append(r)
                if len(group) == 16:
                    flush(wait.pop(r[1].shape))
            print(f"{at + 400:7d} of {len(todo)}, {len(rows) / (time.time() - begin):.0f} a second", flush=True)
        for group in wait.values():
            flush(group)
    out.with_suffix(".json").write_text(json.dumps(rows))
    print(len(rows), "pictures of", len(todo))


# ---- 2. The small model learns ----


class Pictures:
    """A part of a picture with the wished form, and its distances. A source `name:3` counts three times."""

    def __init__(self, sources, close=False):
        self.rows, self.weights, self.own, self.close = [], [], threading.local(), close
        for source in sources:
            name, times = (source.rsplit(":", 1) + ["1"])[:2] if source.rsplit(":", 1)[-1].isdigit() else (source, 1)
            for row in json.loads(Path(name).with_suffix(".json").read_text()):
                self.rows.append((str(Path(name).with_suffix(".bin")), *row))
                self.weights.append(int(times) * next(use for below, use in USE if row[-1] < below))

    def read(self, name, at, n):
        files = self.own.__dict__.setdefault("files", {})  # every thread has its own
        if name not in files:
            files[name] = open(name, "rb", buffering=0)
        files[name].seek(at)
        return np.frombuffer(files[name].read(n), np.uint8)

    def __call__(self, i, form):
        name, at, n, high, wide, _ = self.rows[i]
        raw = self.read(name, at, n + 2 * high * wide)
        p, q = cv2.cvtColor(cv2.imdecode(raw[:n], cv2.IMREAD_COLOR), cv2.COLOR_BGR2RGB), raw[n:].view(np.uint16).reshape(high, wide)
        (H, W), (h, w) = form, p.shape[:2]
        # Mostly nearly all of the picture, as with a phone, and sometimes a small part of it, turned a little.
        whole, much, least, most = (0.3, 0.5, 0.3, 0.7) if self.close else (0.35, 0.6, 0.4, 0.75)
        zoom = 1.0 if random.random() < whole else random.uniform(most, 1.0) if random.random() < much else random.uniform(least, most)
        roll = math.radians(random.gauss(0, 7)) if random.random() < 0.4 else 0.0
        flip = random.choice((-1, 1))
        k = min(w / W, h / H) * zoom  # points of the picture for one point of the part
        x = w / 2 + random.uniform(-1, 1) * max(0, w - W * k) / 2
        y = h / 2 + random.uniform(-1, 1) * max(0, h - H * k) / 2
        c, s = k * math.cos(roll), k * math.sin(roll)
        m = np.array([[flip * c, -s, x - flip * c * (W - 1) / 2 + s * (H - 1) / 2], [flip * s, c, y - flip * s * (W - 1) / 2 - c * (H - 1) / 2]])
        if k > 1.6:  # otherwise fine patterns would become noise
            p = cv2.GaussianBlur(p, (0, 0), 0.35 * k)
        p = cv2.warpAffine(p, m, (W, H), flags=cv2.INTER_LINEAR | cv2.WARP_INVERSE_MAP)
        # The answer has half the size of the part, and the stored distances have another size than the picture.
        t, r = m.copy(), wide / w
        t[:, 2] += (m[:, 0] + m[:, 1]) / 2
        t[:, :2] *= 2
        t = np.array([[r, 0, (r - 1) / 2], [0, r, (r - 1) / 2]]) @ np.vstack([t, [0, 0, 1]])
        q = cv2.warpAffine(q, t, (W // 2, H // 2), flags=cv2.INTER_NEAREST | cv2.WARP_INVERSE_MAP)
        sky = q == SKY
        covers = np.where((q == 0) | sky, np.nan, q / 4000.0 - 9.0).astype(np.float32) + math.log(k * BIG / max(h, w))
        return torch.from_numpy(p), torch.from_numpy(covers.astype(np.float32)), torch.from_numpy(sky)


def batches(pictures, size, steps, small, threads=8):
    """Every batch has one form. Threads are enough, because nearly all of the time goes into reading and turning pictures."""
    cv2.setNumThreads(1)
    weights, order, wait = torch.tensor(pictures.weights, dtype=torch.double), [], deque()
    with ThreadPoolExecutor(threads) as pool:
        for step in range(steps + 8):
            if step < steps:
                form = random.choice(SMALL if step < small else FORMS)
                n = min(size, max(8, int(size * 384 * 288 / (form[0] * form[1])) // 8 * 8))
                if len(order) < n:
                    order = torch.multinomial(weights, len(weights) // 2, True).tolist()
                wait.append([pool.submit(pictures, order.pop(), form) for _ in range(min(n, len(order)))])
            if step >= 8 and wait:
                yield tuple(torch.stack(part).pin_memory() for part in zip(*(f.result() for f in wait.popleft())))


def spoil(x):
    """Dark rooms, wrong colours, moving hands and noise: what a phone around the neck gives."""
    b, one = x.shape[0], lambda spread, n=1: torch.exp(torch.randn(len(x), n, 1, 1, device=x.device) * spread)
    x = x ** one(0.35) * one(0.2) * one(0.08, 3)
    grey = x.mean(1, keepdim=True)
    x = grey + (x - grey) * one(0.3).clamp(0, 2)
    mean = x.mean((1, 2, 3), keepdim=True)
    x = mean + (x - mean) * one(0.2)
    pick = torch.rand(b, device=x.device) < 0.25
    if pick.any():  # the camera moves in one direction
        size, way = random.choice([3, 5, 7, 9]), random.uniform(0, math.pi)
        line = torch.zeros(size, size, device=x.device)
        for t in np.linspace(-1, 1, 4 * size):
            line[round((size - 1) / 2 * (1 + t * math.sin(way))), round((size - 1) / 2 * (1 + t * math.cos(way)))] = 1
        x[pick] = F.conv2d(F.pad(x[pick], [size // 2] * 4, mode="replicate"), (line / line.sum()).expand(3, 1, size, size), groups=3)
    pick = torch.rand(b, device=x.device) < 0.2
    if pick.any():  # a cheap lens
        less = F.interpolate(x[pick], scale_factor=random.uniform(0.35, 0.8), mode="bilinear", antialias=True)
        x[pick] = F.interpolate(less, size=x.shape[-2:], mode="bilinear")
    return (x + torch.randn_like(x) * torch.rand(b, 1, 1, 1, device=x.device) ** 3 * 0.1).clamp(0, 1)


def cost(p, t, sky, focal):
    """How wrong is the size, the form, and are the edges? What is near counts most, and nothing counts beyond 60 metres."""
    ok, top = torch.isfinite(t), math.log(60 / focal)
    t = torch.where(ok, t, 0.0)
    e = torch.where(ok, p.clamp(max=top) - t.clamp(max=top), 0.0)
    w = ok * (8 / (t.exp() * focal).clamp(8, 80)) ** 0.7
    n = w.sum((1, 2)).clamp_min(1)
    size = (w * e.abs()).sum((1, 2)) / n
    form = (w * (e - ((w * e).sum((1, 2)) / n)[:, None, None]).abs()).sum((1, 2)) / n
    edges = 0
    for s in (1, 2, 4, 8):
        a, o = e[:, ::s, ::s], ok[:, ::s, ::s]
        across = (a[:, :, 1:] - a[:, :, :-1]).abs() * (o[:, :, 1:] & o[:, :, :-1])
        along = (a[:, 1:] - a[:, :-1]).abs() * (o[:, 1:] & o[:, :-1])
        edges = edges + (across.sum((1, 2)) + along.sum((1, 2))) / o.sum((1, 2)).clamp_min(1)
    high = (F.relu(top - p) * sky).sum((1, 2)) / (sky.sum((1, 2)) + ok.sum((1, 2))).clamp_min(1)
    good = ok.float().mean((1, 2)) > 0.1
    return [(v * good).sum() / good.sum().clamp_min(1) for v in (size, form, edges)] + [high.mean()]


def train(a):
    pictures = Pictures(a.sources, a.close)
    print(len(pictures.rows), "pictures")
    net = Small().cuda()
    if a.begin:
        net.load_state_dict(torch.load(a.begin, map_location="cuda"))
    # What the encoder has learned from millions of photographs is lost if it changes as fast as the new part.
    part = lambda old, small: [p for n, p in net.named_parameters() if n.startswith("encoder") == old and (p.ndim <= 1) == small]
    groups = [dict(params=part(old, small), lr=a.rate * (0.1 if old else 1), weight_decay=0 if small else 0.03) for old in (True, False) for small in (True, False)]
    optimizer, scale = torch.optim.AdamW(groups, betas=(0.9, 0.98), fused=True), torch.amp.GradScaler("cuda")
    rates = [g["lr"] for g in groups]
    mean = {k: v.detach().clone() for k, v in net.state_dict().items()}  # the mean of the last steps is better than the last one
    sums, begin = torch.zeros(4, device="cuda"), time.time()
    for step, batch in enumerate(batches(pictures, a.batch, a.steps, 0 if a.begin else int(0.35 * a.steps)), 1):
        for g, rate in zip(optimizer.param_groups, rates):
            g["lr"] = rate * min(1, step / 1000) * max(0.01, 0.5 * (1 + math.cos(math.pi * step / a.steps)))
        x, t, sky = (v.cuda(non_blocking=True) for v in batch)
        x = spoil(x.permute(0, 3, 1, 2).contiguous().float() / 255)
        with torch.autocast("cuda", dtype=torch.float16):
            p = net(x)
        size, form, edges, high = parts = cost(p.float(), t, sky, USUAL * max(x.shape[-2:]))
        optimizer.zero_grad(set_to_none=True)
        scale.scale(size + 0.5 * form + 0.6 * edges + high).backward()
        scale.unscale_(optimizer)
        torch.nn.utils.clip_grad_norm_(net.parameters(), 2.0)
        scale.step(optimizer)
        scale.update()
        with torch.no_grad():
            keep = min(0.9998, step / (step + 200))
            for k, v in net.state_dict().items():
                if v.is_floating_point():
                    mean[k].lerp_(v, 1 - keep)
                else:
                    mean[k].copy_(v)
            sums += torch.stack([v.detach() for v in parts])
        if step % 100 == 0:
            print(f"{step:6d} size {{:.3f}} form {{:.3f}} edges {{:.3f}} sky {{:.3f}}".format(*(sums / 100).tolist()), f"{step / (time.time() - begin):.1f} steps a second", flush=True)
            sums.zero_()
        if step % 1000 == 0 or step == a.steps:
            torch.save(mean, a.out + ".part")
            os.replace(a.out + ".part", a.out)


# ---- 3. A file for every device ----


def join(m):
    """A convolution and the normalization after it are one convolution."""
    kids = list(m.named_children())
    for (one, a), (two, b) in zip(kids, kids[1:]):
        if isinstance(a, nn.Conv2d) and isinstance(b, nn.BatchNorm2d):
            setattr(m, one, nn.utils.fusion.fuse_conv_bn_eval(a, b))
            setattr(m, two, getattr(b, "act", nn.Identity()))
    for _, k in kids:
        join(k)


def export(a):
    import onnx
    from onnx import helper, numpy_helper

    torch.set_grad_enabled(False)
    net, x = Small(pretrained=False), torch.rand(1, 3, 384, 288)
    net.load_state_dict(torch.load(a.run, map_location="cpu"))
    before = net.eval()(x)
    join(net)
    assert not any(isinstance(m, nn.BatchNorm2d) for m in net.modules())
    print(f"The joined model differs by {(net(x) - before).abs().max():.6f}")
    axes = {"pixel_values": {0: "batch_size", 2: "height", 3: "width"}, "covers": {0: "batch_size", 1: "half_height", 2: "half_width"}}
    torch.onnx.export(net, x, a.out, input_names=["pixel_values"], output_names=["covers"], opset_version=17, dynamo=False, dynamic_axes=axes)
    model, casts = onnx.load(a.out), []
    for t in model.graph.initializer:  # half as big: the numbers are stored with 16 bits and calculated with 32
        n = numpy_helper.to_array(t)
        if n.dtype == np.float32 and n.size >= 64:
            name = t.name
            t.CopyFrom(numpy_helper.from_array(n.astype(np.float16), name + "_16"))
            casts.append(helper.make_node("Cast", [name + "_16"], [name], to=onnx.TensorProto.FLOAT))
    nodes = casts + list(model.graph.node)
    del model.graph.node[:]
    model.graph.node.extend(nodes)
    about = "How many metres does one point of a picture cover? The answer is the logarithm of that for every second point. With exp and times the focal length in points it gives the distance in metres."
    helper.set_model_props(model, dict(about=about, input="pixel_values: red, green and blue from 0 to 1, height and width in steps of 32", source="https://github.com/GhoshSrinjoy/SENSATION-Voice-assistant"))
    model.producer_name = model.producer_version = model.doc_string = ""
    onnx.checker.check_model(model)
    onnx.save(model, a.out)
    print(f"{a.out}: {os.path.getsize(a.out) / 1e6:.1f} MB,", dict(Counter(n.op_type for n in model.graph.node)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    steps = parser.add_subparsers(required=True)
    p = steps.add_parser("measure", help="measure photographs with the big model")
    p.add_argument("photos", help="a folder or a zip file with photographs")
    p.add_argument("out", help="two files with this name are written: .bin and .json")
    p.add_argument("--code", required=True, help="the folder with the code of the big model")
    p.add_argument("--weights", required=True, help="its file model.safetensors")
    p.set_defaults(run_step=measure)
    p = steps.add_parser("train", help="train the small model")
    p.add_argument("out", help="the file for the small model")
    p.add_argument("sources", nargs="+", help="what measure has written, name:3 counts three times")
    p.add_argument("--steps", type=int, default=60000)
    p.add_argument("--batch", type=int, default=48)
    p.add_argument("--rate", type=float, default=3e-4)
    p.add_argument("--begin", help="go on with this small model")
    p.add_argument("--close", action="store_true", help="show smaller parts of the pictures")
    p.set_defaults(run_step=train)
    p = steps.add_parser("export", help="write the small model as an ONNX file")
    p.add_argument("run", help="what train has written")
    p.add_argument("out", help="the ONNX file")
    p.set_defaults(run_step=export)
    a = parser.parse_args()
    a.run_step(a)
