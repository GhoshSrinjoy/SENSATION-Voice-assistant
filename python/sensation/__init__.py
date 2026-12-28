"""Offline navigation for blind people: walking guide, camera, object tracks and spoken commands.

All calls are local. Nothing in here ever says that a way is free or that somebody can cross a street.

    from sensation import Guide, Navigator, Scene, Sensation

`sensation` on the command line checks the computer, shows the options, sets one up and starts everything together."""

from .core import Proposal, Sensation, Track
from .look import Look
from .navigator import Event, Navigator
from .scene import THINGS, Ahead, Say, Scene, Seen, Thing, View, thing, view
from .walk import Fix, Guide, News, Place, Receiver, Recording, import_map, positions, read_gpx

__version__ = "2.1.0"
__all__ = [
    "Ahead",
    "Event",
    "Fix",
    "Guide",
    "Look",
    "Navigator",
    "News",
    "Place",
    "Proposal",
    "Receiver",
    "Recording",
    "Say",
    "Scene",
    "Seen",
    "Sensation",
    "THINGS",
    "Thing",
    "Track",
    "View",
    "import_map",
    "positions",
    "read_gpx",
    "thing",
    "view",
]
