"""Train two bilingual intent classifiers. No camera, microphone, network or command execution."""

import argparse, collections, hashlib, itertools, json, random, re, struct, time
from pathlib import Path
import numpy as np
import torch

RISK = {"end", "signout", "shutdown", "restart", "quit"}
SLOTS = {
    "time",
    "alarm",
    "timer",
    "noalarm",
    "louder",
    "quieter",
    "mute",
    "volume",
    "around",
    "ahead",
    "press",
    "type",
    "open",
    "close",
    "switch",
    "end",
}


def normal(s):
    return " ".join(
        "".join(c if c.isalnum() else " " for c in s.lower() if c not in "'’").split()
    )


def features(s, large):
    words = normal(s).split()
    out = {}
    for word in words:
        out["w" + word] = 2.4
        x = "^" + word + "$"
        for n in range(3, 6 if large else 5):
            for i in range(len(x) - n + 1):
                out["c" + x[i : i + n]] = 0.72
    for a, b in zip(["^"] + words, words + ["$"]):
        out["b" + a + " " + b] = 1.9
    return out


def spoken(pattern):
    """Every sentence of a pattern: (a|b|) stands for one of these, the empty one included."""
    parts = [p.split("|") for p in re.split(r"[()]", pattern)]
    return [" ".join("".join(x).split()) for x in itertools.product(*parts)]


def load(folder, most=14):
    """The table and the walking patterns, without the sentences that the tests use."""
    tests = (folder.parent / "tests/sentences.tsv").read_text(encoding="utf8").splitlines()
    tests = {normal(line.split("\t")[2]) for line in tests}
    rows = []
    for line in (folder / "sentences.tsv").read_text(encoding="utf8").splitlines():
        source, lang, t, a, s = line.split("\t")
        rows.append(dict(source=source.replace("-translated", ""), lang=lang, tool=t, argument=a, sentence=s))
    rng = random.Random(27)
    for i, line in enumerate((folder / "walking.txt").read_text(encoding="utf8").splitlines()):
        if line.startswith("#"):
            continue
        t, lang, pattern = line.split(" ", 2)
        # A place or a thing in the question stays the business of the router, so the argument is empty here.
        every = sorted(set(spoken(pattern)))
        for s in rng.sample(every, min(most, len(every))):
            rows.append(dict(source=f"walking:{i}", lang=lang, tool=t, argument="", sentence=s))
    rows = [r for r in rows if normal(r["sentence"]) not in tests]
    if len({r["tool"] for r in rows}) != 55:
        raise ValueError("Expected 55 router labels")
    return rows


def split(rows):
    # Group application, place and number substitutions of the same pattern together.
    nums = set(
        "one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty thirty forty fifty sixty seventy eighty ninety hundred eins ein zwei drei vier fünf sechs sieben acht neun zehn elf zwölf fünfzehn zwanzig dreißig vierzig fünfzig sechzig siebzig achtzig neunzig hundert".split()
    )
    parent = list(range(len(rows)))
    first = {}

    def find(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    for i, r in enumerate(rows):
        t, a, s = r["tool"], r["argument"], normal(r["sentence"])
        if a and t in {"time", "open", "close", "switch", "end", "type"}:
            s = s.replace(normal(a), "@")
        family = " ".join(("N" if w.isdigit() or w in nums else w) for w in s.split())
        tags = [("text", normal(r["sentence"])), ("pattern", family)]
        if ":" in r["source"]:
            tags.append(("source", r["source"]))  # a sentence and its translation, or one walking pattern
        for tag in tags:
            parent[find(i)] = find(first.setdefault(tag, i))
    names = ["train", "dev", "test"]
    buckets = {}
    for i in range(len(rows)):
        buckets.setdefault(find(i), []).append(i)
    rng = random.Random(434)
    counts = collections.Counter()
    totals = collections.Counter(r["tool"] for r in rows)
    # Deterministic grouped split. Allocate larger families first to avoid tiny classes disappearing.
    order = list(buckets.values())
    rng.shuffle(order)
    order.sort(key=len, reverse=True)
    for indices in order:
        labels = collections.Counter(rows[i]["tool"] for i in indices)

        def cost(name):
            frac = {"train": 0.76, "dev": 0.12, "test": 0.12}[name]
            return sum(
                (
                    (counts[t, name] + n - totals[t] * frac) ** 2
                    - (counts[t, name] - totals[t] * frac) ** 2
                )
                / (totals[t] * frac)
                for t, n in labels.items()
            )

        name = min(names, key=cost)
        for i in indices:
            r = rows[i]
            r["split"] = name
            counts[r["tool"], name] += 1
    assert all(counts[t, "train"] for t in totals)
    return {name: [r for r in rows if r["split"] == name] for name in names}


def train(parts, profile, device, dest):
    large = profile == "standard"
    start = time.monotonic()
    rows = parts["train"] + parts["dev"] + parts["test"]
    n = len(parts["train"])
    m = n + len(parts["dev"])
    labels = sorted(set(r["tool"] for r in parts["train"]))
    examples = [features(r["sentence"], large) for r in rows]
    df = collections.Counter(f for ex in examples[:n] for f in ex)
    limit = 20000 if large else 4096
    vocab = {f: i for i, (f, count) in enumerate(df.most_common(limit)) if count >= 2}
    scale = np.array(
        [{"w": 2.4, "c": 0.72, "b": 1.9}[f[0]] for f in vocab], dtype=np.float32
    )
    x = np.zeros((len(rows), len(vocab)), dtype=np.float32)
    for i, ex in enumerate(examples):
        for f, v in ex.items():
            if f in vocab:
                x[i, vocab[f]] = v
    x /= np.maximum(1e-8, np.sqrt((x * x).sum(1)))[:, None]
    X = torch.from_numpy(x).to(device)
    y = torch.tensor([labels.index(r["tool"]) for r in rows], device=device)
    torch.manual_seed(502)
    torch.set_num_threads(4)
    model = torch.nn.Linear(len(vocab), len(labels)).to(device)
    torch.nn.init.zeros_(model.weight)
    torch.nn.init.zeros_(model.bias)
    weights = torch.bincount(y[:n]).float().pow(-0.28)
    weights = weights / weights.mean()
    weights[labels.index("none")] = 1.2
    risk = torch.tensor([labels.index(t) for t in sorted(RISK)], device=device)
    optim = torch.optim.AdamW(model.parameters(), lr=0.048, weight_decay=0.025)
    best = (float("inf"), 0, None, None)
    for epoch in range(36):
        model.train()
        for ids in torch.randperm(n, device=device).split(384):
            logits = model(X[ids])
            loss = torch.nn.functional.cross_entropy(logits, y[ids], weight=weights)
            # Extra cost for probability put on destructive actions when their label is wrong.
            wrong = (y[ids, None] != risk[None, :]).float()
            loss = loss + 2.5 * (logits.softmax(-1)[:, risk] * wrong).sum(-1).mean()
            optim.zero_grad(set_to_none=True)
            loss.backward()
            optim.step()
        model.eval()
        with torch.no_grad():
            z = model(X[n:m])
            val = torch.nn.functional.cross_entropy(z, y[n:m]).item()
            if val < best[0]:
                best = (
                    val,
                    epoch,
                    model.weight.detach().cpu().numpy().T.copy(),
                    model.bias.detach().cpu().numpy().copy(),
                )
            if epoch - best[1] >= 5:
                break
    val, epoch, W, b = best
    # Symmetric int8 quantization per feature. We keep the original gain for the L2 norm.
    unit = np.maximum(np.max(np.abs(W), axis=1), 1e-8) / 127
    Q = np.rint(W / unit[:, None]).clip(-127, 127).astype(np.int8)

    def score(i, j):
        z = X[i:j] @ torch.from_numpy(Q.astype("f") * unit[:, None]).to(
            device
        ) + torch.from_numpy(b).to(device)
        return (z.argmax(1) == y[i:j]).float().mean().item()

    # Protect unknown high-cost requests at runtime. Never let a model score alone authorize them.
    slots = {}
    for r in parts["train"]:
        t, a, s = r["tool"], r["argument"], normal(r["sentence"])
        if t in SLOTS | RISK and t != "type":
            if s in slots and slots[s] != (t, a):
                slots[s] = ("none", "")
            else:
                slots[s] = (t, a)
    path = dest / (profile + ".bin")
    with path.open("wb") as fp:

        def string(s):
            v = s.encode("utf8")
            fp.write(struct.pack("<H", len(v)))
            fp.write(v)

        fp.write(b"SENR01")
        fp.write(struct.pack("<HII", len(labels), len(vocab), len(slots)))
        for t in labels:
            string(t)
        fp.write(b.astype("<f4").tobytes())
        for f, i in vocab.items():
            string(f)
            fp.write(
                struct.pack("<ff", float(scale[i] ** 2), float(unit[i] * scale[i]))
            )
            fp.write(Q[i].tobytes())
        for s, (t, a) in sorted(slots.items()):
            string(s)
            string(t)
            string(a)
    report = dict(
        profile=profile,
        features=len(vocab),
        labels=len(labels),
        slots=len(slots),
        bytes=path.stat().st_size,
        epochs=epoch + 1,
        dev_loss=val,
        training_s=round(time.monotonic() - start, 3),
        dev_top1=score(n, m),
        test_top1=score(m, len(rows)),
        sha256=hashlib.sha256(path.read_bytes()).hexdigest(),
    )
    print(report, flush=True)
    return report


def main():
    parser = argparse.ArgumentParser()
    here = Path(__file__).resolve().parent
    parser.add_argument("--dest", type=Path, default=here.parent / "engine/models")
    args = parser.parse_args()
    args.dest.mkdir(exist_ok=True, parents=True)
    parts = split(load(here))
    print({k: len(v) for k, v in parts.items()})
    for profile in ("compact", "standard"):
        train(parts, profile, "cpu", args.dest)


if __name__ == "__main__":
    main()
