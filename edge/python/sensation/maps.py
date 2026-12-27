"""Offline maps by region. The data is from OpenStreetMap (ODbL), the files for regions are made by Geofabrik."""

import hashlib
import json
import re
import time
import urllib.error
import urllib.request
from dataclasses import dataclass
from pathlib import Path

from . import install, walk

INDEX = "https://download.geofabrik.de/index-v1-nogeom.json"
CREDIT = "Map data from OpenStreetMap contributors, Open Database License, openstreetmap.org/copyright."


@dataclass(frozen=True)
class Region:
    id: str
    name: str
    parents: tuple[str, ...]
    url: str

    def __str__(self):
        return ", ".join([self.name, *self.parents])


def _plain(text):
    """München, Muenchen and munchen are the same region."""
    text = text.lower().replace("ä", "a").replace("ö", "o").replace("ü", "u").replace("ß", "ss")
    return " ".join(re.sub(r"[^a-z0-9]+", " ", text).split())


def regions(folder=None) -> list[Region]:
    """Every region that can be loaded. The list is kept for 30 days, and longer without a connection."""
    path = Path(folder or install.home()) / "maps/regions.json"
    if not path.exists() or time.time() - path.stat().st_mtime > 30 * 86400:
        try:
            with install._open(urllib.request.Request(INDEX)) as answer:
                data = answer.read()
            json.loads(data)
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(data)
        except (OSError, ValueError) as e:
            if not path.exists():
                raise install.SetupError(f"The list of regions could not be loaded ({e}). Is there a connection?") from e
    all_ = {f["properties"]["id"]: f["properties"] for f in json.loads(path.read_text("utf8"))["features"]}
    out = []
    for p in all_.values():
        up, parents = p.get("parent"), []
        while up in all_:
            parents.append(all_[up]["name"])
            up = all_[up].get("parent")
        if url := p["urls"].get("pbf"):
            out.append(Region(p["id"], p["name"], tuple(parents), url))
    return out


def find(name: str, folder=None) -> list[Region]:
    """The regions with this name, the best first. One result means that it is clear."""
    want, all_ = _plain(name), regions(folder)
    for fits in (
        lambda r: want in (_plain(r.name), _plain(r.id)),
        lambda r: want in _plain(r.name),
        lambda r: any(w in _plain(r.name).split() for w in want.split()),
    ):
        if got := [r for r in all_ if fits(r)]:
            return sorted(got, key=lambda r: (len(r.name), r.name))
    return []


def installed(folder=None) -> dict[str, Path]:
    """The maps on this computer."""
    # A map is a folder or a file, depending on the version that made it.
    return {p.stem: p for p in sorted((Path(folder or install.home()) / "maps").glob("*.map"))}


def size(region: Region) -> int:
    """How many bytes have to be loaded."""
    with install._open(urllib.request.Request(region.url, method="HEAD")) as answer:
        return int(answer.headers.get("Content-Length") or 0)


def load(region: Region, folder=None, say=print) -> Path:
    """Loads a region, turns it into a map and deletes what was loaded. Takes a minute for a big city."""
    folder = Path(folder or install.home()) / "maps"
    name = region.id.replace("/", "-")
    raw, target = folder / f"loading/{name}.osm.pbf", folder / f"{name}.map"
    raw.parent.mkdir(parents=True, exist_ok=True)
    try:
        with install._open(urllib.request.Request(region.url + ".md5")) as answer:
            md5 = answer.read(200).decode().split()[0]
        total, start = size(region), raw.stat().st_size if raw.exists() else 0
        if start < total:
            say(f"Loading {region.name}, {max(1, total >> 20)} MB.")
            headers = {"Range": f"bytes={start}-"} if start else {}
            with install._open(urllib.request.Request(region.url, headers=headers)) as answer:
                have = start if answer.status == 206 else 0
                told = 4 * have // total
                with open(raw, "ab" if have else "wb") as f:
                    while block := answer.read(1 << 18):
                        f.write(block)
                        have += len(block)
                        if total > 50_000_000 and 4 * have // total > told and have < total:
                            told = 4 * have // total
                            say(f"{told * 25} percent.")
    except (OSError, urllib.error.URLError, IndexError) as e:
        raise install.SetupError(f"{region.name} could not be loaded ({e}). The next try goes on where this one stopped.") from e
    h = hashlib.md5(usedforsecurity=False)
    with open(raw, "rb") as f:
        while block := f.read(1 << 20):
            h.update(block)
    if h.hexdigest() != md5:
        raw.unlink()
        raise install.SetupError("The file did not arrive correctly, so I deleted it. Please try again.")
    say("Making the map.")
    say(walk.import_map(raw, target, region.name))
    raw.unlink()
    say(CREDIT)
    return target


def choose(name, folder=None) -> Path:
    """A map by its file name or by the name of its region, if it is on this computer."""
    if Path(name).exists():
        return Path(name)
    there = installed(folder)
    for key, path in there.items():
        if _plain(name) == _plain(key) or _plain(name) == _plain(key.rsplit("-", 1)[-1]):
            return path
    have = f" You have {', '.join(there)}." if there else ""
    raise install.SetupError(f"I have no map with the name {name}.{have} Load one with: sensation-edge map {name}")
