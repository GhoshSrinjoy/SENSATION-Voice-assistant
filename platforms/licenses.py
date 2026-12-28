"""Writes engine/licenses.txt again: the licenses of everything that is compiled into the engine or into the app for Android.
Run it after a change of the Cargo.lock files. With --check it only says whether the file is still right."""

import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
FILE = ROOT / "engine/licenses.txt"
CRATES = [("engine/Cargo.toml", "--features", "import,location"), ("platforms/android/native/Cargo.toml",)]
OTHERS = [
    ("AndroidX, the libraries for the camera, for going on in the background, and what they need", "https://developer.android.com/jetpack/androidx"),
    ("Dagger", "https://dagger.dev"),
    ("Guava, the interface ListenableFuture", "https://github.com/google/guava"),
    ("Jakarta Dependency Injection and javax.inject", "https://jakarta.ee"),
    ("Kotlin and its coroutines", "https://kotlinlang.org"),
    ("The standard library of Rust", "https://github.com/rust-lang/rust"),
]


def crates():
    """Every crate that ends up in a library. The ones that only help the compiler do not."""
    found = {}
    for manifest, *more in CRATES:
        command = ["cargo", "metadata", "--format-version", "1", "--locked", "--manifest-path", str(ROOT / manifest), *more]
        about = json.loads(subprocess.run(command, stdout=subprocess.PIPE, check=True, encoding="utf8").stdout)
        crate = {p["id"]: p for p in about["packages"]}
        needs = {n["id"]: [d["pkg"] for d in n["deps"] if any(k["kind"] is None for k in d["dep_kinds"])] for n in about["resolve"]["nodes"]}
        seen, todo = set(), [about["resolve"]["root"]]
        while todo:
            i = todo.pop()
            if i not in seen and not any("proc-macro" in t["kind"] for t in crate[i]["targets"]):
                seen.add(i)
                todo += needs[i]
        found |= {(crate[i]["name"], crate[i]["version"]): crate[i] for i in seen if crate[i]["source"]}
    return [found[key] for key in sorted(found)]


def texts(crate, name):
    """The files with a license in the folder of a crate. Many have one for each license that somebody can choose."""
    files = [f for f in Path(crate["manifest_path"]).parent.iterdir() if f.is_file() and re.match(r"(?i)licen[cs]e|copying|notice|copyright", f.name)]
    chosen = [f for f in files if name in f.name.lower()] or [f for f in files if "apache" not in f.name.lower()]
    return [f.read_text("utf8").replace("\r\n", "\n").strip() for f in sorted(chosen)]


def write():
    apache, own = [], []
    for c in crates():
        name = f"{c['name']} {c['version']}"
        if "Apache-2.0" in c["license"]:
            apache.append((name, c["repository"], c))
        else:
            kind = ("MIT" if "MIT" in c["license"] else c["license"]) + " License"
            text = "\n\n".join(texts(c, "mit" if "MIT" in c["license"] else c["license"].lower()))
            assert text, f"{name} has no text for {c['license']}"
            own.append((f"{name}, {kind}", c["repository"], text))
    license = next(t for _, _, c in apache for t in texts(c, "apache") if t.startswith("Apache License") and "APPENDIX" in t)
    lines = ["=== What other people have made ===", ""]
    lines += ["These parts are compiled into the engine of SENSATION, or only into its app for Android."]
    lines += ["Where a part lets everybody choose a license, it is used under the Apache License 2.0.", ""]
    lines += ["=== Under the Apache License 2.0 ===", "", *(f"{name}: {link}" for name, link in [(n, link) for n, link, _ in apache] + OTHERS), ""]
    for name, link, text in own:
        lines += [f"=== {name} ===", "", link or "", "", text, ""]
    return "\n".join([*lines, "=== The Apache License 2.0 ===", "", license, ""])


if __name__ == "__main__":
    new = write()
    if "--check" not in sys.argv:
        FILE.write_text(new, "utf8", newline="\n")
    elif FILE.read_text("utf8") != new:
        sys.exit("engine/licenses.txt is not right any more. Run: python platforms/licenses.py")
