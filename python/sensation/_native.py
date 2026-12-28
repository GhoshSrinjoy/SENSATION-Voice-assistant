"""The compiled core and its functions. See include/sensation.h for their contract."""

import ctypes as c
import sys
from pathlib import Path

EXTENSION = {"win32": ".dll", "darwin": ".dylib"}.get(sys.platform, ".so")
library = c.CDLL(str(Path(__file__).with_name("native" + EXTENSION)))


class Box(c.Structure):
    _fields_ = [
        ("class_id", c.c_uint32),
        ("confidence", c.c_float),
        ("xyxy", c.c_float * 4),
    ]


class Track(c.Structure):
    _fields_ = [
        ("id", c.c_uint64),
        ("observation", Box),
        ("velocity", c.c_float * 2),
        ("observations", c.c_uint32),
    ]


class Proposal(c.Structure):
    _fields_ = [
        ("tool", c.c_char * 32),
        ("status", c.c_char * 16),
        ("argument", c.c_char * 1025),
    ]


class Fix(c.Structure):
    _fields_ = [
        ("lat", c.c_double),
        ("lon", c.c_double),
        ("accuracy", c.c_float),
        ("time", c.c_double),
    ]


class View(c.Structure):
    _fields_ = [
        ("light", c.c_float),
        ("contrast", c.c_float),
    ]


class Seen(c.Structure):
    _fields_ = [
        ("id", c.c_uint64),
        ("class_id", c.c_uint32),
        ("level", c.c_uint32),
        ("degrees", c.c_float),
        ("metres", c.c_float),
        ("seconds", c.c_float),
    ]


class Ahead(c.Structure):
    _fields_ = [
        ("id", c.c_uint64),
        ("known", c.c_uint32),
        ("level", c.c_uint32),
        ("degrees", c.c_float),
        ("metres", c.c_float),
        ("seconds", c.c_float),
        ("x", c.c_float),
        ("y", c.c_float),
    ]


class Thing(c.Structure):
    _fields_ = [
        ("group", c.c_uint32),
        ("width", c.c_float),
        ("height", c.c_float),
    ]


class Event(c.Structure):
    _fields_ = [
        ("kind", c.c_uint32),
        ("level", c.c_uint32),
        ("degrees", c.c_float),
        ("pattern", c.c_uint32 * 5),
    ]


class State(c.Structure):
    _fields_ = [
        ("pictures", c.c_uint64),
        ("too_old", c.c_uint32),
        ("warns", c.c_uint32),
        ("latency", c.c_uint32),
        ("latency_95", c.c_uint32),
        ("position", c.c_uint32),
        ("going", c.c_uint32),
    ]


Progress = c.CFUNCTYPE(None, c.POINTER(c.c_char), c.c_size_t, c.c_void_p)

_H, _P = c.c_void_p, c.POINTER
_U32, _I32, _U64, _SIZE, _F32, _F64, _TEXT = c.c_uint32, c.c_int32, c.c_uint64, c.c_size_t, c.c_float, c.c_double, c.c_char_p


def _checked(code, function, args):
    if code == -5:
        raise RuntimeError(f"The engine has failed in {function.__name__}.")
    return code


def _function(name, result, *args):
    f = getattr(library, "sensation_" + name)
    f.restype, f.argtypes = result, list(args)
    if result is _I32:
        f.errcheck = _checked
    return f


open_ = _function("open", _H, _TEXT, _SIZE, _U64, _U32)
close = _function("close", None, _H)
width = _function("width", _U32, _H)
profile = _function("profile", _U32, _H)
reset = _function("reset", None, _H)
pace = _function("pace", None, _H, _U32)
route = _function("route", _I32, _H, _TEXT, _SIZE, _P(Proposal))
track = _function("track", _I32, _H, _U64, _U64, _P(Box), _SIZE, _P(Track))
free_mib = _function("free_mib", _U64)

guide_open = _function("guide_open", _H, _TEXT, _SIZE, _TEXT, _SIZE)
guide_close = _function("guide_close", None, _H)
guide_update = _function("guide_update", _I32, _H, _P(Fix))
guide_facing = _function("guide_facing", None, _H, _F32)
guide_ask = _function("guide_ask", _I32, _H, _U32)
guide_find = _function("guide_find", _I32, _H, _TEXT, _SIZE, _U32)
guide_go = _function("guide_go", _I32, _H, _F64, _F64, _TEXT, _SIZE, _TEXT, _SIZE, _U32)
guide_leave = _function("guide_leave", None, _H)
guide_text = _function("guide_text", _H, _H, _P(_SIZE))
map_import = _function("map_import", _I32, _TEXT, _SIZE, _TEXT, _SIZE, _TEXT, _SIZE, Progress, _H, _TEXT, _SIZE)

place_open = _function("place_open", _H, _TEXT, _SIZE)
place_close = _function("place_close", None, _H)
place_next = _function("place_next", _I32, _H, _U32, _P(Fix))
place_text = _function("place_text", _H, _H, _P(_SIZE))
gpx = _function("gpx", c.c_int64, _TEXT, _SIZE, _P(Fix), _SIZE)

scene_open = _function("scene_open", _H, _F32, _F32, _F32, _F32)
scene_close = _function("scene_close", None, _H)
scene_reset = _function("scene_reset", None, _H)
scene_class = _function("scene_class", _I32, _H, _U32, _TEXT, _SIZE, _U32, _F32, _F32)
scene_update = _function("scene_update", _I32, _H, _U64, _P(Track), _SIZE, _P(Seen))
scene_up = _function("scene_up", None, _H, _U64, _F32, _F32, _F32)
scene_depth = _function("scene_depth", _I32, _H, _U64, _H, _SIZE, _U32, _U32)
scene_ahead = _function("scene_ahead", _I32, _H, _P(Ahead))
scene_look_for = _function("scene_look_for", None, _H, c.c_int64)
scene_say = _function("scene_say", _I32, _H, _U64, _I32, _P(Seen))
scene_describe = _function("scene_describe", _I32, _H)
scene_text = _function("scene_text", _H, _H, _P(_SIZE))

thing = _function("thing", _I32, _TEXT, _SIZE, _P(Thing), _TEXT, _SIZE)
labels = _function("labels", _I32, _TEXT, _SIZE, _TEXT, _SIZE)
cannot = _function("cannot", _I32, _TEXT, _SIZE, _TEXT, _SIZE)
finder_open = _function("finder_open", _H, _TEXT, _SIZE, _F32, _TEXT, _SIZE)
finder_close = _function("finder_close", None, _H)
finder_find = _function("finder_find", _I32, _H, _H, _H, _U32, _P(Box))

ways_open = _function("ways_open", _H, _P(_F32), _U32, _F32)
ways_close = _function("ways_close", None, _H)
ways_took = _function("ways_took", _I32, _H, _F32, _U64)
ways_failed = _function("ways_failed", _I32, _H, _U64)
ways_went = _function("ways_went", _I32, _H, _U32, _U64)

look_open = _function("look_open", _H, _TEXT, _SIZE, _I32, _F32, _F32, _F32)
look_close = _function("look_close", None, _H)
look_begin = _function("look_begin", _I32, _H, _P(_U64), _U32, _U32)
look_up = _function("look_up", None, _H, _U64, _F32, _F32, _F32)
look_distances = _function("look_distances", _I32, _H, _U64, _H, _SIZE, _U32, _U32)
look_names = _function("look_names", _I32, _H, _U64, _F64, _F64, _P(Box), _SIZE)
look_update = _function("look_update", _I32, _H, _U64, _P(Seen))
look_say = _function("look_say", _I32, _H, _U64, _I32, _P(Seen))
look_ahead = _function("look_ahead", _I32, _H, _P(Ahead))
look_describe = _function("look_describe", _I32, _H)
look_for = _function("look_for", _I32, _H, _TEXT, _SIZE)
look_dropped = _function("look_dropped", _U32, _H)
look_text = _function("look_text", _H, _H, _P(_SIZE))

navigator_open = _function("navigator_open", _H, _U32)
navigator_close = _function("navigator_close", None, _H)
navigator_map = _function("navigator_map", _I32, _H, _H)
navigator_guide = _function("navigator_guide", _H, _H)
navigator_look = _function("navigator_look", _H, _H)
navigator_place = _function("navigator_place", _I32, _H, _TEXT, _SIZE, _F64, _F64)
navigator_places = _function("navigator_places", _I32, _H)
navigator_speaks = _function("navigator_speaks", _I32, _H, _I32)
navigator_voice_fails = _function("navigator_voice_fails", _I32, _H, _TEXT, _SIZE)
navigator_tick = _function("navigator_tick", _I32, _H, _U64)
navigator_waits = _function("navigator_waits", _I32, _H)
navigator_order = _function("navigator_order", _I32, _H)
navigator_event = _function("navigator_event", _I32, _H, _P(Event))
navigator_fix = _function("navigator_fix", _I32, _H, _P(Fix), _U64)
navigator_received = _function("navigator_received", _I32, _H, _P(Fix), _TEXT, _SIZE, _I32, _U64)
navigator_camera = _function("navigator_camera", _I32, _H, _TEXT, _SIZE, _I32, _F32, _F32, _F32, _F64)
navigator_watch = _function("navigator_watch", _I32, _H, _U64)
navigator_no_picture = _function("navigator_no_picture", _I32, _H, _TEXT, _SIZE, _U64)
navigator_picture = _function("navigator_picture", _I32, _H, _U64)
navigator_looked = _function("navigator_looked", _I32, _H, _U64, _I32, _U64)
navigator_stopped = _function("navigator_stopped", _I32, _H, _U32, _TEXT, _SIZE, _U64)
navigator_battery = _function("navigator_battery", _I32, _H, _U32, _I32, _U64)
navigator_ask = _function("navigator_ask", _I32, _H, _TEXT, _SIZE, c.c_int64, _U64, _P(Event))
navigator_answered = _function("navigator_answered", _I32, _H, _TEXT, _SIZE, _I32, _U64, _P(Event))
navigator_state = _function("navigator_state", _I32, _H, _U64, _P(State))
navigator_text = _function("navigator_text", _H, _H, _P(_SIZE))

view = _function("view", _I32, _H, _SIZE, _U32, _U32, _U32, _U32, _P(View))
prepare = _function(
    "prepare", _I32, _H, _SIZE, _U32, _U32, _U32, _U32, _I32, c.c_float * 3, c.c_float * 3, _H, _U32, _U32
)


def text(function, handle) -> str:
    """The text that belongs to a handle. It is copied, because the next call replaces it."""
    n = c.c_size_t()
    p = function(handle, c.byref(n))
    return c.string_at(p, n.value).decode() if n.value else ""


def pixels(picture):
    """Address, bytes, width, height, stride and channels of a picture from NumPy or anything else with a buffer.
    The last item keeps the memory alive and must be held during the call."""
    view = memoryview(picture)
    if view.format not in ("B", "b", "c") or view.ndim not in (2, 3):
        raise ValueError("A picture has the form (height, width) or (height, width, colours) with one byte per colour")
    height, wide = view.shape[:2]
    channels = view.shape[2] if view.ndim == 3 else 1
    packed = view.ndim == 2 and view.strides[1] == 1 or view.ndim == 3 and view.strides[1:] == (channels, 1)
    if not packed or view.strides[0] < wide * channels:
        # Mirrored, turned or cut in a way that has no simple line length.
        import numpy

        return pixels(numpy.ascontiguousarray(picture))
    stride = view.strides[0]
    size = stride * (height - 1) + wide * channels if height and wide else 0
    address = getattr(picture, "ctypes", None)
    if address is not None:
        return address.data, size, wide, height, stride, channels, picture
    if not view.c_contiguous:
        view, stride = memoryview(view.tobytes()), wide * channels
        size = stride * height
    raw = view.cast("B") if not view.readonly else bytearray(view)
    memory = (c.c_ubyte * len(raw)).from_buffer(raw)
    return c.addressof(memory), size, wide, height, stride, channels, memory
