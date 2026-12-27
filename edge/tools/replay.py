"""Replay a local video through DETR and the installed SENSATION wheel. No camera access."""

import argparse
import json
import math
import os
from pathlib import Path
import time

os.environ["HF_HUB_OFFLINE"] = "1"
os.environ["USE_HUB_KERNELS"] = "NO"
import av
import torch
from transformers import DetrForObjectDetection
from sensation import Sensation


class Detector:
    def __init__(self, model, device, example, width):
        self.model = model
        self.x = torch.empty(example.shape, dtype=torch.uint8, device=device)
        self.x.copy_(torch.from_numpy(example))
        self.mean = torch.tensor([0.485, 0.456, 0.406], device=device)[
            None, :, None, None
        ]
        self.std = torch.tensor([0.229, 0.224, 0.225], device=device)[
            None, :, None, None
        ]
        self.size = (
            max(32, 32 * round(width * example.shape[0] / example.shape[1] / 32)),
            width,
        )
        self.mask = torch.ones((1, *self.size), device=device, dtype=torch.long)
        self.graph = None
        if device == "cuda":
            stream = torch.cuda.Stream()
            stream.wait_stream(torch.cuda.current_stream())
            with torch.cuda.stream(stream):
                for _ in range(3):
                    self.run()
                self.graph = torch.cuda.CUDAGraph()
                with torch.cuda.graph(self.graph, stream=stream):
                    self.result = self.run()
            torch.cuda.current_stream().wait_stream(stream)
        else:
            self.run()

    def run(self):
        image = torch.nn.functional.interpolate(
            self.x.permute(2, 0, 1)[None].float(),
            self.size,
            mode="bilinear",
            align_corners=False,
            antialias=True,
        )
        result = self.model(
            pixel_values=((image / 255 - self.mean) / self.std).to(self.model.dtype),
            pixel_mask=self.mask,
        )
        scores, classes = result.logits[0].float().softmax(-1)[:, :-1].max(-1)
        center, size = result.pred_boxes[0].float().split(2, -1)
        boxes = torch.cat((center - size / 2, center + size / 2), 1).clamp(0, 1)
        return torch.cat((classes.float()[:, None], scores[:, None], boxes), 1)

    def __call__(self, image):
        self.x.copy_(torch.from_numpy(image))
        if self.graph:
            self.graph.replay()
            result = self.result
        else:
            result = self.run()
        boxes = []
        for cls, p, l, t, r, b in result.cpu().tolist():
            if (
                p >= 0.5
                and r > l
                and b > t
                and self.model.config.id2label[int(cls)] != "N/A"
            ):
                boxes.append((int(cls), p, l, t, r, b))
        return sorted(boxes, key=lambda box: -box[1])[:64]


@torch.inference_mode()
def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checkpoint", type=Path)
    parser.add_argument("clip", type=Path)
    parser.add_argument("--cpu", action="store_true")
    parser.add_argument("--frames", type=int, default=120)
    parser.add_argument("--fps", type=int, default=30)
    args = parser.parse_args()
    if args.frames < 1:
        parser.error("--frames must be positive")
    device = "cuda" if torch.cuda.is_available() and not args.cpu else "cpu"
    torch.set_num_threads(min(4, os.cpu_count() or 1))
    model = (
        DetrForObjectDetection.from_pretrained(args.checkpoint, local_files_only=True)
        .eval()
        .to(device)
    )
    if device == "cuda":
        model.half()
    cache = {}
    latencies = []
    dropped = 0
    observed = 0
    previous = -1
    with av.open(str(args.clip)) as video, Sensation(fps=args.fps) as runtime:
        for i, frame in enumerate(video.decode(video=0)):
            if i >= args.frames:
                break
            if frame.time is None:
                raise ValueError("Video has no presentation time")
            ts = round(1000 * frame.time)
            if ts <= previous:
                raise ValueError(
                    "Expected strictly increasing timestamps in milliseconds"
                )
            previous = ts
            image = frame.to_ndarray(format="rgb24")
            width = runtime.width
            if width not in cache:
                cache[width] = Detector(model, device, image, width)
            if tuple(cache[width].x.shape) != image.shape:
                raise ValueError("Source resolution changed")
            start = time.perf_counter_ns()
            boxes = cache[width](image)
            age = math.ceil((time.perf_counter_ns() - start) / 1e6)
            # Present replay timestamps to the tracker with measured processing delay.
            try:
                observed += len(runtime.track(ts + age, ts, boxes))
            except ValueError as err:
                if str(err) != "Stale frame":
                    raise
                dropped += 1
            latencies.append((time.perf_counter_ns() - start) / 1e6)
    if not latencies:
        raise ValueError("No decoded frames")
    latencies.sort()
    print(
        json.dumps(
            {
                "device": device,
                "frames": len(latencies),
                "widths": list(cache),
                "observations": observed,
                "stale_frames": dropped,
                "p50_ms": latencies[(len(latencies) - 1) // 2],
                "p95_ms": latencies[math.ceil(0.95 * len(latencies)) - 1],
            },
            indent=2,
        )
    )


if __name__ == "__main__":
    main()
