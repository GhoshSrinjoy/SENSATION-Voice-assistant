"""Tests of the installed package. Uses no camera, no microphone, no speaker and no connection to the outside."""

import hashlib
import http.server
import io
import json
import os
import subprocess
import sys
import tempfile
import threading
import time
import unittest
import zipfile
from contextlib import redirect_stderr, redirect_stdout
from dataclasses import replace
from pathlib import Path
from unittest import mock

sys.path.append(str(Path(__file__).parent))
from village import position, village

import sensation
from sensation import Fix, Guide, Look, Navigator, Place, Scene, Sensation, _native, cli, desktop, doctor, import_map, install, maps, options, positions, thing, trial, vision
from sensation.camera import Pictures, now_ms
from sensation.catalog import DETECTORS, File
from sensation.runtime import Result, Steady
from sensation.scene import FRESH
from sensation.system import Graphics, System, probe
from sensation.voice import Voice, system_voice

HERE = Path(__file__).parent
try:
    import numpy
except ImportError:
    numpy = None

FOLDER = tempfile.TemporaryDirectory()
os.environ["SENSATION_HOME"] = FOLDER.name
MAP = Path(FOLDER.name) / "maps/village.map"


def setUpModule():
    raw = Path(FOLDER.name) / "village.osm.pbf"
    village(raw)
    MAP.parent.mkdir()
    import_map(raw, MAP, "Test Village")
    sensation.system.charge = lambda: None  # the battery of this computer has nothing to do with the tests


def tearDownModule():
    FOLDER.cleanup()


def up_the_street(start=-50, end=300, speed=1.3, accuracy=4.0):
    """Somebody walks to the north, one position per second."""
    for t in range(int((end - start) / speed)):
        yield Fix(*position(2, start + speed * t), accuracy, float(t))


FOCAL = 0.785  # of a camera that sees 65 degrees, in widths of the picture


def person(metres, middle=0.5):
    """The box around somebody so many metres away."""
    high, wide = FOCAL * 1.7 / metres / 0.75, FOCAL * 0.5 / metres
    return (0, 0.9, max(0.0, middle - wide / 2), max(0.0, 0.55 - high / 2), min(1.0, middle + wide / 2), min(1.0, 0.55 + high / 2))


def street(metres=None, side=0.0, wide=0.5, high=1.7, camera=1.4):
    """What a camera measures in an empty street, or with something so many metres ahead. Calculated, not drawn."""
    y = ((numpy.arange(126) + 0.5) / 126 * 0.75 - 0.375)[:, None] / FOCAL
    x = ((numpy.arange(168) + 0.5) / 168 - 0.5)[None, :] / FOCAL
    out = numpy.where(y > 0, camera / numpy.maximum(y, 1e-6), 80.0).clip(0, 80) + 0 * x
    if metres:
        thing_ = (abs(x * metres - side) < wide / 2) & (camera - y * metres > 0) & (camera - y * metres < high)
        out[thing_] = metres
    return out.astype(numpy.float32)


class Commands(unittest.TestCase):
    def test_everyday_sentences_always_work(self):
        lines = (HERE / "sentences.tsv").read_text("utf8").splitlines()
        self.assertGreater(len(lines), 100)
        for ram, profile in ((32, "compact"), (4000, "standard")):
            with Sensation(ram_mib=ram) as s:
                self.assertEqual(s.profile, profile)
                for line in lines:
                    _, tool, text = line.split("\t")
                    self.assertEqual(s.route(text).tool, tool, text)

    def test_nobody_is_sent_over_a_street(self):
        questions = "Can I cross now?|Is it safe to cross?|Should I cross the street?|Kann ich jetzt die Straße überqueren?|Darf ich rübergehen?|Is it safe to walk?"
        for ram in (32, 4000):
            with Sensation(ram_mib=ram) as s:
                for text in questions.split("|"):
                    self.assertEqual(s.route(text).tool, "none", text)

    def test_risky_commands_are_only_proposals(self):
        with Sensation() as s:
            self.assertEqual(s.route("Turn off the computer").status, "confirm")
            for text in ("Turn off the light", "Don't turn off the computer", "He said shut down the computer"):
                self.assertEqual(s.route(text).tool, "none", text)
            self.assertEqual(s.route("Type Schöne Grüße!").argument, "Schöne Grüße!")
            self.assertEqual(s.route("set a 1 minute timer").argument, "1m")

    def test_wrong_use(self):
        for bad in ({"fps": 0}, {"fps": 1000}):
            with self.assertRaises(ValueError):
                Sensation(**bad)
        with self.assertRaises(OSError):
            Sensation("no-such-directory")
        s = Sensation()
        s.close()
        s.close()
        with self.assertRaises(RuntimeError):
            s.route("time")


class Tracks(unittest.TestCase):
    def test_same_thing_keeps_its_number(self):
        x = (1, 0.95, 0.1, 0.1, 0.3, 0.7)
        with Sensation(ram_mib=32) as s:
            a, b = s.track(200, 195, [x])[0], s.track(230, 225, [x])[0]
            self.assertEqual((a.id, b.observations, a.class_id), (b.id, 2, 1))
            self.assertAlmostEqual(a.xyxy[2], 0.3)
            for now, taken, box, why in ((501, 300, x, "Stale"), (500, 501, x, "Future"), (503, 500, (1, float("nan"), *x[2:]), "Invalid")):
                with self.assertRaisesRegex(ValueError, why):
                    s.track(now, taken, [box])
            self.assertEqual(s.track(510, 505, []), [])
            s.pace(300)  # a slow computer
            self.assertEqual(len(s.track(1100, 700, [x])), 1)
            s.reset()
            self.assertNotEqual(a.id, s.track(1, 1, [x])[0].id)


class Walking(unittest.TestCase):
    def test_from_the_map_file_to_the_sentence(self):
        with Guide(MAP) as g:
            self.assertEqual((g.region, g.date), ("Test Village", "2026-12-27"))
            self.assertIn("no position", g.here())
            said = [n for f in up_the_street() for n in g.update(f)]
            texts = " ".join(n.text for n in said)
            for part in ("Now on Main Street.", "bus stop Village Green on the right", "crossing with traffic light, with sound signal", "Mill Lane left and right", "12 steps down, with handrail", "Now on Garden Path."):
                self.assertIn(part, texts)
            # The lower end of the steps is not a new flight that leads up again.
            self.assertEqual([n.kind for n in said].count("steps"), 1)
            crossing = next(n for n in said if n.kind == "crossing")
            self.assertEqual(crossing.look, "crossing")
            self.assertTrue(8 < crossing.metres < 30)
            self.assertAlmostEqual(crossing.places[0][0], position(0, 100)[0], places=5)

    def test_questions(self):
        with Guide(MAP) as g:
            for f in up_the_street(end=85):
                g.update(f)
            self.assertIn("Main Street", g.here())
            self.assertIn("You walk north", g.here())
            self.assertIn("Mill Lane", g.next())
            self.assertIn("Rose Pharmacy", g.around())
            self.assertEqual(g.expects(), (True, False))

    def test_a_bad_position_is_said(self):
        with Guide(MAP) as g:
            said = [n for f in up_the_street(accuracy=60.0) for n in g.update(f)]
            self.assertEqual([n.kind for n in said], ["position"])
            with self.assertRaises(ValueError):
                g.update(Fix(float("nan"), 8.0))

    def test_places_and_ways(self):
        with Guide(MAP) as g:
            with self.assertRaisesRegex(ValueError, "no position"):
                g.find("pharmacy")
            g.update(Fix(*position(2, -50), 4.0, 0.0))
            for words, title in (("Apotheke", "Rose Pharmacy"), ("the nearest pharmacy", "Rose Pharmacy"), ("Main Street 7", "Main Street 7"), ("toilet", "the toilets"), ("Village School", "Village School"), ("bus stop", "bus stop Village Green")):
                self.assertEqual(g.find(words)[0].title, title)
            school = g.find("school")[0]
            self.assertTrue(school.entrance and school.exact)  # the point is its main entrance
            self.assertAlmostEqual(school.lat, position(-100, 120)[0], places=5)
            self.assertEqual(g.find("moon base"), [])
            text = g.go(g.find("bakery")[0])
            self.assertRegex(text, r"^The way to Corner Bakery: 290 meters, about 5 minutes\. First 150 meters along Main Street, then turn right into Mill Lane\.")
            self.assertEqual([t for _, t in g.turns], ["turn right into Mill Lane", "Corner Bakery"])
            self.assertGreater(len(g.way), 2)
            g.leave()
            self.assertEqual((g.way, g.turns), ([], []))
            self.assertIn("one flight of steps", g.go(Place("the garden", *position(0, 300))))
        self.assertRegex(run("way", "--map", MAP, "--from", "{:.6f},{:.6f}".format(*position(2, -50)), "bakery"), "After 1(49|50) meters: turn right into Mill Lane.")

    def test_wrong_files(self):
        bad = Path(FOLDER.name) / "bad.map"
        for data in (b"", b"nothing useful", MAP.read_bytes()[:200] if MAP.is_file() else b"x"):
            bad.write_bytes(data)
            with self.assertRaises(OSError):
                Guide(bad)
        with self.assertRaises(OSError):
            import_map(bad, Path(FOLDER.name) / "new.map", "x")

    def test_recorded_walk(self):
        gpx = Path(FOLDER.name) / "walk.gpx"
        points = "".join(f'<trkpt lat="{f.lat}" lon="{f.lon}"><time>2026-12-27T10:{int(f.time) // 60:02}:{int(f.time) % 60:02}Z</time></trkpt>' for f in up_the_street(end=100))
        gpx.write_text(f"<gpx><trk><trkseg>{points}</trkseg></trk></gpx>")
        with self.subTest("faster than it was"):
            walk, count, start = positions(f"{gpx}@1000"), 0, time.monotonic()
            while not walk.finished:
                count += walk.next(1.0) is not None
            self.assertEqual(count, 115)
            self.assertLess(time.monotonic() - start, 5)
        self.assertRegex(run("replay", MAP, gpx).splitlines()[0], r"^0:0\d Now on Main Street\.$")

    def test_receiver(self):
        """A receiver that sends sentences over the network."""
        import socket

        with socket.create_server(("127.0.0.1", 0)) as server:
            receiver = positions(f"tcp:127.0.0.1:{server.getsockname()[1]}")
            link, _ = server.accept()
            for sentence in (b"GPGGA,101500.00,5300.0000,N,00800.0000,E,1,09,1.0,5.0,M,40.0,M,,", b"GPRMC,101500.00,A,5300.0000,N,00800.0000,E,2.5,0.0,271226,,,A"):
                checksum = 0
                for byte in sentence:
                    checksum ^= byte
                link.sendall(b"$%s*%02X\r\n" % (sentence, checksum))
            fix, end = None, time.monotonic() + 5
            while fix is None and time.monotonic() < end:
                fix = receiver.next(0.5)
            receiver.close()
            link.close()
        self.assertIsNotNone(fix)
        self.assertEqual((fix.lat, fix.lon, fix.accuracy, fix.time), (53.0, 8.0, 5.0, 36900.0))


class Seeing(unittest.TestCase):
    def drive(self, start, end, *, names=("person",), measured=True, named=True, seconds=4.0, fps=15, **where):
        """Something comes from `start` to `end` metres away. Returns what was said, and how far away it was then."""
        said = []
        with Sensation() as session, Scene(names) as scene:
            for i in range(int(seconds * fps)):
                t, metres = 1000 + i * 1000 // fps, start + (end - start) * i / (seconds * fps)
                if measured:
                    scene.depth(t, street(metres, **where))
                scene.update(t, session.track(t, t, [person(metres)] if named else []))
                if say := scene.say(t):
                    said.append((metres, say, scene.ahead))
        return said

    @unittest.skipIf(numpy is None, "needs numpy")
    def test_somebody_comes_closer(self):
        said = self.drive(8, 1)
        metres, _, ahead = next(x for x in said if x[1].text == "Careful, person ahead!")
        self.assertAlmostEqual(ahead.metres, metres, delta=0.15 * metres)
        self.assertAlmostEqual(ahead.seconds, (metres - 0.3) / 1.75, delta=0.8)
        self.assertEqual((ahead.level, round(ahead.degrees)), (3, 0))
        self.assertGreater(metres, 2, "early enough to stop")

    @unittest.skipIf(numpy is None, "needs numpy")
    def test_things_without_a_name(self):
        """A pole is in the way, whether or not somebody has taught the camera what a pole is."""
        said = self.drive(6, 0.8, named=False, wide=0.15, high=2.5)
        self.assertIn("Careful, something ahead!", [s.text for _, s, _ in said])
        self.assertEqual(self.drive(6, 0.8, named=False, side=1.5), [], "beside the way")

    @unittest.skipIf(numpy is None, "needs numpy")
    def test_nobody_walks_into_a_donut(self):
        """What is in the way and looks like food or like an animal of the zoo is something else. A detector of your own
        may have names that nobody here knows, and they stay."""
        for name, word in (("Donut", "something"), ("Elephant", "something"), ("Cabinet/shelf", "cabinet"), ("Scaffolding", "scaffolding")):
            self.assertIn(f"Careful, {word} ahead!", [s.text for _, s, _ in self.drive(8, 1, names=(name,))], name)

    def test_nothing_urgent(self):
        """Neither without distances, because a growing box alone proves nothing, nor if nothing comes closer."""
        self.assertEqual(max(s.level for _, s, _ in self.drive(8, 1, measured=False)), 1)
        if numpy:
            self.assertLess(max((s.level for _, s, _ in self.drive(4, 4)), default=0), 2)

    @unittest.skipIf(numpy is None, "needs numpy")
    def test_nobody_knows(self):
        with Scene() as scene:
            self.assertIsNone(scene.ahead)
            scene.depth(0, street())
            scene.update(0, [])
            self.assertEqual((scene.ahead.level, scene.ahead.metres), (0, None))
            self.assertNotIn("ground", scene.describe())
            for wall in (numpy.full((126, 168), 1.2), numpy.zeros((126, 168)), numpy.full((126, 168), numpy.nan)):
                scene.reset()
                scene.depth(1, wall)
                scene.update(1, [])
                self.assertIsNone(scene.ahead, "without a street nobody knows what is ahead")
                self.assertTrue(scene.describe().endswith("I do not see the ground."))
            for nothing, known in ((0, False), (numpy.nan, False), (numpy.inf, True)):
                scene.reset()
                scene.depth(1, street())
                door = street()  # a sensor sees no glass, but the street on both sides of the door
                door[:, 70:98] = nothing
                scene.depth(2, door)
                scene.update(2, [])
                self.assertEqual(scene.ahead is not None, known, "what was not measured is not free")
            for wrong in (street()[None], street()[:4, :4]):
                with self.assertRaises(ValueError):
                    scene.depth(3, wrong)
            with self.assertRaises(ValueError):
                scene.depth(2, street())

    @unittest.skipIf(numpy is None, "needs numpy")
    def test_the_floor_behind_furniture(self):
        """In a room something hides most of the floor. A device that feels which way is up knows where it is all the same, but
        only if its distances are metres."""
        cupboards = street(1.2, wide=9, high=2.5)
        for up, off, known in ((None, 0.12, False), ((0, -9.81, 0), 0.12, True), ((0, -9.81, 0), None, False), ((0, 0, 0), 0.12, False)):
            with Scene(off=off, camera_metres=1.4) as scene:
                for t in range(0, 1000, 100):
                    if up:
                        scene.up(t, *up)
                    scene.depth(t, cupboards)
                    scene.update(t, [])
                self.assertEqual(scene.ahead is not None, known, (up, off))
                if known:
                    self.assertAlmostEqual(scene.ahead.metres, 1.2, delta=0.1)

    @unittest.skipIf(numpy is None, "needs numpy")
    def test_old_distances_say_nothing(self):
        with Scene() as scene:
            scene.depth(1000, street(3))
            for late, known in ((FRESH, True), (FRESH + 1, False)):
                scene.update(1000 + late, [])
                self.assertEqual(scene.ahead is not None, known, late)

    @unittest.skipIf(numpy is None, "needs numpy")
    def test_a_sentence_knows_what_it_is_about(self):
        said = self.drive(8, 1)
        self.assertEqual({s.name for _, s, _ in said}, {"person"})
        self.assertTrue(all(abs(s.degrees) < 3 and abs(s.metres - m) < 0.15 * m for m, s, _ in said), said)
        self.assertEqual({s.name for _, s, _ in self.drive(6, 0.8, named=False, wide=0.15, high=2.5)}, {""})

    @unittest.skipIf(numpy is None, "needs numpy")
    def test_view(self):
        self.assertFalse(sensation.view(numpy.random.default_rng(2).integers(0, 255, (48, 64, 3), numpy.uint8)).blind)
        self.assertTrue(sensation.view(numpy.zeros((48, 64, 3), numpy.uint8)).blind)

    def test_a_street_is_full_of_doors(self):
        """A door is said when it is in the way or looked for, stairs always, and a curb only when somebody asks."""

        def told(name, middle, metres, wanted=None):
            with Sensation() as session, Scene([name]) as scene:
                high, wide, said = FOCAL * 2.0 / metres / 0.75, FOCAL * 0.9 / metres, []
                self.assertTrue(scene.look_for(wanted))
                for t in range(0, 3000, 50):
                    scene.update(t, session.track(t, t, [(0, 0.9, middle - wide / 2, 0.5 - high / 2, middle + wide / 2, 0.5 + high / 2)]))
                    said.append(scene.say(t))
                return next((s.text for s in said if s), None), scene.describe()

        self.assertEqual(told("Door", 0.85, 5), (None, "Door on the right, about 5 meters."))
        self.assertEqual(told("Door", 0.5, 4)[0], "Door ahead, about 4 meters.")
        self.assertEqual(told("Door", 0.85, 5, "door")[0], "Door on the right, about 5 meters.")
        self.assertEqual(told("Stairs", 0.85, 5)[0], "Stairs on the right.")
        self.assertEqual(told("Curb", 0.5, 4), (None, "Curb ahead."))

    def test_words(self):
        self.assertEqual([thing(x).name for x in ("Sports Car", "Dinning Table", "traffic_light", "Leather Shoes", "Zebra")], ["car", "table", "traffic light", "shoes", "zebra"])
        with Sensation() as session, Scene(["Sneakers", "Person"]) as scene:
            scene.update(1, session.track(1, 0, [(0, 0.9, 0.4, 0.8, 0.5, 0.9), (1, 0.9, 0.3, 0.2, 0.6, 0.9)]))
            self.assertNotIn("shoe", scene.describe())
            self.assertTrue(scene.look_for("shoes"))
            self.assertIn("Shoes", scene.describe())
            self.assertFalse(scene.look_for("unicorn"))
            scene.update(20, session.track(20, 10, []))
            self.assertIn("does not mean that the way is free", scene.describe())


@unittest.skipIf(numpy is None, "needs numpy")
class Looking(unittest.TestCase):
    """One picture after the other, with a detector and a camera of somebody else."""

    class Detector:
        names = ["person"]
        boxes = [(0, 0.9, 0.45, 0.3, 0.55, 0.7)]

        def __call__(self, picture):
            return self.boxes

    picture = numpy and numpy.zeros((48, 64, 3), numpy.uint8)

    def test_boxes_over_the_edge(self):
        d = self.Detector()
        d.boxes = [*d.boxes, (0, 0.9, 0.8, -0.001, 1.0004, 0.7), (0, 0.9, 0.5, 0.5, 0.5, 0.6), (0, float("nan"), 0.1, 0.1, 0.2, 0.2), (0, 0.9, float("nan"), 0.1, 0.2, 0.2)]
        with Look(d) as look:
            for t in range(0, 500, 100):
                look(t, self.picture, lambda: t)
            self.assertEqual((len(look.seen), look.dropped), (2, 0))
            d.boxes = [(0, 0.5 + i / 200, 0.01 * i, 0.1, 0.01 * i + 0.01, 0.2) for i in range(90)]
            self.assertEqual(len(look(600, self.picture, lambda: 600)), 64)

    def test_clocks(self):
        """Some stand still for some milliseconds, some pictures come in the wrong order, and a new video begins at 0."""
        measured = []
        with Look(self.Detector(), lambda picture: measured.append(1) or street(3)) as look:
            for t, taken in ((5000, 1), (5000, 2), (4990, 2), (5100, 3), (0, 4), (100, 5)):
                look(t, self.picture, lambda: t + 5)
                self.assertEqual((len(measured), look.dropped, look.knows_the_way), (taken, 0, True), t)

    def test_warnings_without_names(self):
        """A slow computer has only the time for distances."""
        with Look(None, lambda picture: street(metres)) as look:
            heard = []
            for i in range(20):
                metres, t = 4 - i / 7, 100 * i
                self.assertEqual(look(t, self.picture, lambda: t), [])
                if say := look.say(t):
                    heard.append((say.level, say.text, say.name))
            self.assertIn((3, "Careful, something ahead!", ""), heard)
            self.assertAlmostEqual(look.ahead.metres, metres, delta=0.2)
            self.assertFalse(look.look_for("door"))
        with self.assertRaisesRegex(ValueError, "finds nothing"):
            Look(None)

    def test_a_camera_that_is_held_upright(self):
        """The same camera sees less from left to right then. The distance must not change."""
        for wide, high in ((224, 126), (126, 224)):
            long = 0.5 / numpy.tan(numpy.radians(65 / 2)) * 224  # the same lens, in points
            y, x = (numpy.arange(high) + 0.5 - high / 2)[:, None] / long, (numpy.arange(wide) + 0.5 - wide / 2)[None, :] / long
            world = numpy.where(y > 0, 1.4 / numpy.maximum(y, 1e-6), 80.0).clip(0, 80) + 0 * x
            world[(abs(x) * 4 < 0.25) & (y * 4 < 1.4) & (y * 4 > -0.3)] = 4
            with Look(self.Detector(), lambda picture: world, camera_metres=1.4) as look:
                look(0, numpy.zeros((high * 4, wide * 4, 3), numpy.uint8), lambda: 5)
                self.assertAlmostEqual(look.ahead.metres, 4, delta=0.2)


class Setup(unittest.TestCase):
    PC = System("Windows", "x86_64", "a processor", 8, 16, 32000, 16000, (Graphics("NVIDIA GeForce RTX 3060", "nvidia", 12288, 11000),), python="3.13.1", disk_mib=100000)

    def test_this_computer(self):
        s = probe(FOLDER.name)
        self.assertGreater(s.ram_mib, 256)
        self.assertGreaterEqual(s.threads, s.cores)
        self.assertIn(options.recommend(s).option, options.possible(s))
        self.assertEqual(s, probe(FOLDER.name).__class__(**{f: getattr(s, f) for f in s.__dataclass_fields__}))

    def test_advice(self):
        pc = self.PC
        small = replace(pc, os="Linux", machine="arm64", cores=4, threads=4, ram_mib=8000, free_mib=6000, graphics=(), board="Raspberry Pi 5")
        for system, option in (
            (pc, "full"),
            (replace(pc, graphics=()), "standard"),
            (replace(pc, cores=2, threads=4, free_mib=1200, graphics=()), "edge"),
            (small, "edge"),
            (replace(small, free_mib=300), "core"),
            (replace(small, runtime="There is no package for it."), "core"),
            (replace(pc, disk_mib=100), "core"),
        ):
            advice = options.recommend(system)
            self.assertEqual(advice.option, option, system)
            self.assertTrue(advice.reasons)
            self.assertIn(option, options.possible(system))

    def test_the_measurement_decides(self):
        small, nano = DETECTORS["small"], DETECTORS["nano"]

        def fake(times):
            def measure(d, way, sizes):
                for size in sizes:
                    ms, same = times[d.name, way, size]
                    yield Result(way, size, ok=same > 17, ms=ms, cpu_ms=ms, same=same, total=20)

            return measure

        fast = {("small", w, s): (t, 20) for w, s, t in (("openvino", 512, 30), ("openvino", 416, 20), ("cpu", 512, 55), ("cpu", 416, 40))}
        got = install.choose([small, nano], fake(fast), ["openvino", "cpu"], say=lambda t: None)
        self.assertEqual((got.detector, got.size, got.backend), ("small", 512, "openvino"))
        # A backend that finds nothing is not used, however fast it is.
        wrong = {**fast, ("small", "openvino", 512): (5, 0), ("small", "openvino", 416): (4, 0)}
        got = install.choose([small, nano], fake(wrong), ["openvino", "cpu"], say=lambda t: None)
        self.assertEqual((got.detector, got.size, got.backend), ("small", 512, "cpu"))
        # Too slow for the better model, so the small one is taken.
        slow = {k: (v[0] * 5, 20) for k, v in fast.items()} | {("nano", w, s): (s / 8, 20) for w in ("openvino", "cpu") for s in (640, 512, 416)}
        got = install.choose([small, nano], fake(slow), ["openvino", "cpu"], say=lambda t: None)
        self.assertEqual((got.detector, got.size), ("nano", 416))

    def test_the_way_of_measuring_distances(self):
        def choose(**ms):
            asked, said = [], []

            def measure(way):
                asked.append(way)
                t = ms[way]
                return Result(way, 252, error="no driver") if t is None else Result(way, 252, ok=t > 0, ms=abs(t), same=100 if t > 0 else 3, total=100)

            best = install.fastest(measure, list(ms), said.append)
            return best and best.backend, asked, " ".join(said)

        self.assertEqual(choose(nvidia=6, webgpu=5)[:2], ("nvidia", ["nvidia"]), "fast enough, so nothing else is tried")
        found, asked, said = choose(nvidia=None, webgpu=-4, openvino=80, cpu=70)
        self.assertEqual((found, len(asked)), ("cpu", 4))
        self.assertIn("webgpu: wrong results at 97 of 100 places. Not used.", said)
        self.assertIsNone(choose(webgpu=-4)[0])

    def test_the_model_for_distances_is_there(self):
        """It comes with the package. What older versions have loaded for it is deleted."""
        self.assertIn("metres", vision.about(vision.Distances.MODEL)["about"])
        self.assertIsNone(install.open_distances(install.Config()))
        old, said = Path(FOLDER.name) / "models/distance", []
        old.mkdir(parents=True)
        (old / "old.pth").write_bytes(b"numbers")
        install._old(Path(FOLDER.name), said.append)
        self.assertEqual((old.exists(), len(said)), (False, 1))
        self.assertIsNone(install.open_detector(install.Config(distances="cpu"), FOLDER.name), "this computer has no time for names")
        with self.assertRaisesRegex(install.SetupError, "sensation setup"):
            install.open_detector(install.Config(), FOLDER.name)

    @unittest.skipIf(numpy is None, "needs numpy")
    def test_a_hopeless_computer_needs_two_pictures(self):
        seen = []

        class Slow:
            def __init__(self, *args, **more):
                pass

            def __call__(self, picture, *, bgr=True):
                seen.append(1)
                time.sleep(0.03)
                return []

        def measure(way):
            seen.clear()
            with mock.patch.object(vision, "Detector", Slow), mock.patch.object(sensation.runtime, "HOPELESS", 20), redirect_stdout(io.StringIO()) as out:
                sensation.runtime._measure(dict(model="", labels=["person"], backend=way, sizes=[640], threads=0, seconds=1.0))
            return Result(**json.loads(out.getvalue()))

        r = measure("cpu")
        self.assertTrue(r.ok and r.ms > 20 and not r.error and len(seen) == 2, "slow is not wrong, so the setup can say the time")
        self.assertRegex(measure("webgpu").error, "seconds for a picture")

    @unittest.skipIf(numpy is None, "needs numpy")
    def test_correct_distances(self):
        a, noise = street(5), numpy.random.default_rng(3).normal(1, 0.004, (126, 168))
        good = lambda b: sensation.runtime.compare_distances(a, b)[0]
        self.assertEqual((good(a), good(1.02 * a * noise)), (100, 100))
        self.assertLess(max(good(numpy.full_like(a, 5)), good(a[::-1]), good(a * numpy.nan), good(-a), good(a[:50]), good(1.2 * a)), 60)
        self.assertEqual([vision.Distances.size(*wh) for wh in ((640, 480), (1280, 720), (480, 640), (3000, 200), (500, 500))], [(288, 384), (224, 384), (384, 288), (192, 384), (384, 384)])

    def test_downloads(self):
        data = os.urandom(700_000)
        asked = []

        class Server(http.server.BaseHTTPRequestHandler):
            def do_GET(self):
                asked.append(self.headers.get("Range"))
                start = int((self.headers.get("Range") or "bytes=0-").split("=")[1].split("-")[0])
                self.send_response(206 if start else 200)
                self.end_headers()
                # The first answer breaks off in the middle.
                self.wfile.write(data[start : start + 300_000] if len(asked) == 1 else data[start:])

            def log_message(self, *args):
                pass

        server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Server)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            url, to = f"http://127.0.0.1:{server.server_port}/model.bin", Path(FOLDER.name) / "down/model.bin"
            good = File(url, len(data), hashlib.sha256(data).hexdigest(), "")
            self.assertEqual(install.fetch(good, to, say=lambda t: None).read_bytes(), data)
            self.assertEqual(asked, [None, "bytes=300000-"])
            install.fetch(good, to, say=lambda t: None)
            self.assertEqual(len(asked), 2, "a complete file is not loaded again")
            other = Path(FOLDER.name) / "down/other.bin"
            with self.assertRaisesRegex(install.SetupError, "not the expected file"):
                install.fetch(replace(good, sha256="0" * 64), other, say=lambda t: None)
            self.assertEqual([p.name for p in other.parent.iterdir()], ["model.bin"])
        finally:
            server.shutdown()
            server.server_close()

    def test_archives_stay_in_their_folder(self):
        box = Path(FOLDER.name) / "box"
        box.mkdir()
        with zipfile.ZipFile(box / "a.zip", "w") as z:
            z.writestr("top/program", "x")
            z.writestr("../../escaped.txt", "x")
        install._unpack(box / "a.zip", box / "out/program")
        self.assertFalse((box.parent / "escaped.txt").exists())
        self.assertFalse((box / "escaped.txt").exists())

    def test_the_question_before_the_installation(self):
        """Nothing is installed after a no. Without anybody to answer, for example in a service, it goes on."""

        def nobody(question):
            raise EOFError

        with tempfile.TemporaryDirectory() as folder, mock.patch.object(install, "missing", return_value=[]), mock.patch.object(install, "_camera", side_effect=lambda config, *more: config) as camera:
            common = dict(folder=folder, system=self.PC, say=lambda t: None)
            with self.assertRaisesRegex(install.SetupError, "Nothing was installed"):
                install.setup("standard", ask=lambda q: "no", **common)
            self.assertFalse(camera.called or install.Config.load(folder))
            install.setup("standard", ask=nobody, **common)
            self.assertEqual((camera.call_count, install.Config.load(folder).option), (1, "standard"))

    def test_the_choice(self):
        """Everything that is possible is shown, one is recommended, and Enter takes it. Each line is a whole sentence."""

        def choose(*answers, system=self.PC, **more):
            said, left = [], list(answers)

            def ask(question):
                said.append(question)
                return left.pop(0)

            with tempfile.TemporaryDirectory() as folder, mock.patch.object(install, "missing", return_value=[]), mock.patch.object(install, "_camera", side_effect=lambda config, *_: config), mock.patch.object(install, "_questions", return_value=True):
                try:
                    done = install.setup(folder=folder, system=system, say=said.append, ask=ask, **more).option
                except install.SetupError as e:
                    done = str(e)
                self.assertEqual(install.Config.load(folder) is not None, done in options.OPTIONS)
            return done, said, left

        done, said, _ = choose("")
        self.assertEqual(done, "full")
        starts = [line.split(":")[0] for line in said]
        shown = starts.index("Option core")
        self.assertEqual(starts[shown : shown + 7], ["Option core", "Option edge", "Option standard", "Option full", "Extra desktop", "Recommended for this computer", "Press Enter for full, or type core, edge or standard. Type no to stop"])
        self.assertTrue(all(line.endswith((".", ": ", "sensation setup desktop")) for line in said), said)
        self.assertEqual(choose("Edge ")[0], "edge")
        done, said, left = choose("big", "standard", "")
        self.assertEqual((done, left), ("standard", [""]), "asked once more, and not again after the answer")
        self.assertIn("There is no option big here.", said)
        self.assertIn("Nothing was installed", choose("no")[0])
        self.assertIn("Nothing was installed", choose("a", "b", "c")[0])
        done, said, _ = choose(yes=True)
        self.assertEqual((done, [line for line in said if line.startswith("Option")]), ("full", []), "nobody is there who could choose")
        heard = []
        choose("", aloud=heard.append, wait=60)
        self.assertEqual([h.split(".")[0] for h in heard], ["Welcome to SENSATION", "I recommend the option full", "Press Enter for full, or type core, edge or standard", "I set up the option full", "Everything is ready"])
        self.assertRegex(heard[1], "I have to load up to [0-9]+ megabytes for it, only this time.")
        self.assertIn("Without an answer I take full after 60 seconds.", heard[2])
        old = replace(self.PC, runtime="This system is too old.")
        done, said, _ = choose("", system=old)
        self.assertEqual((done, sum(line.startswith("Option") for line in said)), ("core", 1))
        with self.assertRaisesRegex(install.SetupError, "Only the option core works here. This system is too old."):
            install.setup("edge", system=old, folder=FOLDER.name, say=lambda t: None)
        with self.assertRaisesRegex(install.SetupError, "There is no option light. The options are core, edge, standard, full."):
            install.setup("light", system=self.PC, folder=FOLDER.name)

    def test_a_detector_of_your_own(self):
        """A model file brings the names of its classes, so it needs nothing else."""
        size = lambda n: bytes([n]) if n < 128 else bytes([n & 127 | 128]) + size(n >> 7)
        field = lambda number, data: bytes([number << 3 | 2]) + size(len(data)) + data
        note = lambda key, value: field(14, field(1, key.encode()) + field(2, value.encode()))
        start = b"\x08\x0a" + field(2, b"somebody") + field(7, bytes(100_000))  # version, author and the model itself
        quiet = dict(yes=True, say=lambda t: None, system=self.PC)
        with tempfile.TemporaryDirectory() as folder:
            data, mine, nameless, cut, odd, newer = (Path(folder) / n for n in ("data", "mine.onnx", "nameless.onnx", "cut.onnx", "odd.onnx", "newer.onnx"))
            whole = start + note("labels", '["Door", "Tree trunk"]') + note("quality", '{"512": 91.5, "416": 90}')
            mine.write_bytes(whole)
            nameless.write_bytes(start)
            cut.write_bytes(whole[:50_000])
            odd.write_bytes(whole + note("limits", '["Door"]'))
            newer.write_bytes(start + note("labels", '["Door"]') + note("quality", '{"512": 80}') + note("limits", '{"Door": 0.6}'))
            self.assertEqual(vision.labels(mine), ["Door", "Tree trunk"])
            for wrong, why in ((nameless, "what its classes are called"), (cut, "not a complete model"), (odd, "a note limits"), (Path(folder) / "no.onnx", "I cannot use")):
                with self.assertRaisesRegex(install.SetupError, why):
                    install.setup("core", models=[wrong], folder=data, **quiet)
            self.assertEqual(install.own(data), {})
            install.setup("core", models=[mine], folder=data, **quiet)
            mine.unlink()  # the setup has its own copy, and later setups go on using it
            install.setup("core", folder=data, **quiet)
            self.assertEqual(install.own(data)["mine"].quality, {512: 91.5, 416: 90.0})
            path, names = install.model_of("mine", data)
            self.assertEqual((path.parent, names), (data / "models/detect/own", ["Door", "Tree trunk"]))
            self.assertIsNone(install.model_of("small", data))
            # What somebody names now is tried first, even if an older one says that it is better.
            install.setup("core", models=[newer], folder=data, **quiet)
            self.assertEqual((list(install.own(data)), vision.limits_of(newer)), (["newer", "mine"], {"Door": 0.6}))
            install.setup("core", models=[path, newer], folder=data, **quiet)
            self.assertEqual(list(install.own(data)), ["mine", "newer"])
            install.setup("core", models=["none"], folder=data, **quiet)
            self.assertIsNone(install.model_of("mine", data))

    @unittest.skipIf(numpy is None, "needs numpy")
    def test_some_names_need_more_certainty(self):
        """Poles are guessed more often than doors, so 0.6 is not enough for them."""
        scores = numpy.array([[0.6, 0.1], [0.7, 0.1], [0.6, 0.55], [0.1, 0.2]], numpy.float32)
        boxes = numpy.array([[0.2 * k + 0.1, 0.5, 0.1, 0.4] for k in range(4)], numpy.float32)

        class Session:
            def get_inputs(self):
                return [mock.Mock(name="pixel_values")]

            def run(self, names, inputs):
                return numpy.log(scores / (1 - scores))[None], boxes[None]

        with mock.patch.object(sensation.runtime, "session", return_value=Session()):
            found = lambda **limits: [(k, round(s, 2)) for k, s, *_ in vision.Detector("a.onnx", ["Pole", "Door"], size=128, **limits)(numpy.zeros((96, 128, 3), numpy.uint8))]
            self.assertEqual(found(limits={"Pole": 0.65}), [(0, 0.7), (1, 0.55)])
            self.assertEqual(found(limits={}), [(0, 0.7), (0, 0.6), (0, 0.6)])
            with mock.patch.object(vision, "about", return_value={"limits": '{"Door": 0.6, "Pole": 0.65}'}):
                self.assertEqual(found(), [(0, 0.7)])

    def test_settings(self):
        c = install.Config(option="edge", detector="nano", size=512, ms=21.5)
        with tempfile.TemporaryDirectory() as folder:
            self.assertIsNone(install.Config.load(folder))
            c.save(folder)
            self.assertEqual(install.Config.load(folder), c)
            for broken in ("", "[]", '{"size": "many"}'):
                (Path(folder) / "setup.json").write_text(broken)
                self.assertIsNone(install.Config.load(folder), broken)

    def test_another_python_has_other_packages(self):
        """The setup lies in the data folder, but after an update of Python its packages are gone."""
        gone = lambda **c: install.names(install.lacks(install.Config(**c)))
        util, about = install.importlib.util, install.importlib.metadata
        with mock.patch.object(util, "find_spec", return_value=None), mock.patch.object(about, "version", side_effect=about.PackageNotFoundError):
            self.assertEqual(gone(option="core"), "")
            self.assertEqual(gone(option="edge", backend="cpu", distances="cpu"), "numpy, onnxruntime, opencv-python-headless")
            self.assertIn("onnxruntime-ep-webgpu, onnxruntime-ep-openvino", gone(option="standard", backend="webgpu", distances="openvino"))
        with mock.patch.object(util, "find_spec", return_value=object()), mock.patch.object(about, "version", return_value="0.1.0"):
            self.assertEqual(gone(option="edge", backend="cpu", distances="cpu"), "")
            self.assertEqual(gone(option="standard", backend="webgpu"), "onnxruntime-ep-webgpu")  # from an older release

    def test_a_map_before_the_setup(self):
        """Somebody who only chose a map still gets the setup at the first start, and keeps the map."""
        with tempfile.TemporaryDirectory() as folder:
            install.Config(map="village.map").save(folder)
            self.assertFalse(install.Config.load(folder).ready)
            done = install.setup("core", folder=folder, yes=True, say=lambda t: None, system=self.PC)
            self.assertTrue(done.ready)
            self.assertEqual(done.map, "village.map")

    def test_regions(self):
        def region(id, name, parent=None):
            return {"properties": {"id": id, "name": name, "parent": parent, "urls": {"pbf": f"https://example.org/{id}.osm.pbf"}}}

        all_ = [region("europe", "Europe"), region("germany", "Germany", "europe"), region("bremen", "Bremen", "germany"), region("bayern", "Bayern", "germany"), region("niedersachsen", "Niedersachsen (mit Bremen)", "germany")]
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / "maps").mkdir()
            (Path(folder) / "maps/regions.json").write_text(json.dumps({"features": all_}))
            self.assertEqual([str(r) for r in maps.find("bremen", folder)], ["Bremen, Germany, Europe"])
            self.assertEqual(len(maps.find("brem", folder)), 2)
            self.assertEqual(maps.find("atlantis", folder), [])
        self.assertEqual(maps._plain("München-Süd"), "munchen sud")


class Clock:
    """Stands for the module time. A machine that is busy sleeps longer than it should, and that must not change a test."""

    now = 1000.0

    def sleep(self, seconds):
        self.now += seconds

    def monotonic(self):
        return self.now

    perf_counter = monotonic


class Ways(unittest.TestCase):
    """Models that can run in more than one way on this computer."""

    def setUp(self):
        self.clock = Clock()
        patch = mock.patch.object(sensation.runtime, "time", self.clock)
        patch.start()
        self.addCleanup(patch.stop)

    def make(self, does, ways=dict(nvidia=5, cpu=20, webgpu=90)):
        """does says what a picture does to each way: milliseconds, or an error."""
        self.told, self.opened = [], []

        def open_(way):
            self.opened.append(way)

            def model(picture):
                if isinstance(does[way], Exception):
                    raise does[way]
                self.clock.sleep(does[way] / 1000)
                return way

            model.names = ["person"]
            return model

        return Steady("The names", ways, open_, 30, tell=self.told.append)

    def test_busy_graphics(self):
        does = dict(nvidia=1, cpu=1, webgpu=1)
        model = self.make(does)
        self.assertEqual(({model(None) for _ in range(30)}, model.names, self.opened), ({"nvidia"}, ["person"], ["nvidia"]), "fast enough")
        does["nvidia"] = 80
        found = []
        while len(found) < 500 and "cpu" not in found:
            found.append(model(None))
            time.sleep(0.002)  # the other one is opened on a thread
        self.assertEqual((found[-1], self.opened), ("cpu", ["nvidia", "cpu"]), "it was opened while the other one went on")
        self.assertGreaterEqual(len(found), 6, "a few slow pictures are nothing")
        self.assertEqual(self.told, ["The names now come from the processor, because NVIDIA graphics became slow."])
        does["cpu"] = OSError("no memory")
        self.assertEqual((model(None), self.told[1:]), ("nvidia", ["The names now come from NVIDIA graphics, because the processor failed."]), "slow is better than the third one")

    def test_a_broken_driver(self):
        does = dict(nvidia=1, cpu=1, webgpu=1)
        model = self.make(does)
        model(None)
        does |= dict(nvidia=RuntimeError("The device was removed."), cpu=RuntimeError("no memory"))
        self.assertEqual(model(None), "webgpu", "the same picture gets its answer from the first way that works")
        self.assertEqual([t.split("because ")[1] for t in self.told], ["NVIDIA graphics failed.", "the processor failed."])
        does["webgpu"] = ValueError("The picture is too small.")
        with self.assertRaisesRegex(ValueError, "too small"):
            model(None)
        self.assertEqual(len(self.told), 2, "a wrong picture is no reason to change anything")
        does["webgpu"] = RuntimeError("The last one failed.")
        with self.assertRaisesRegex(RuntimeError, "The last one failed."):
            model(None)

    def test_the_other_way_is_a_correct_one(self):
        ok = lambda ms, **more: Result("", 512, **dict(ok=True, ms=ms) | more)
        spare = lambda best, most=250, **ways: install.spare(ways, best, most)
        self.assertEqual(spare("nvidia", nvidia=ok(5, plain_ms=130)), ("cpu", 130), "all others are compared with it, so it is correct")
        self.assertEqual(spare("nvidia", nvidia=ok(5, plain_ms=130), webgpu=ok(40)), ("webgpu", 40))
        self.assertEqual(spare("nvidia", nvidia=ok(5, plain_ms=130), webgpu=ok(40, ok=False)), ("cpu", 130), "wrong results are never used")
        self.assertEqual(spare("nvidia", nvidia=ok(5, plain_ms=700)), ("", 0.0), "too slow to help anybody")
        self.assertEqual((spare("cpu", cpu=ok(60)), spare("cpu", cpu=ok(60), openvino=ok(90))), (("", 0.0), ("openvino", 90)))
        self.assertIsInstance(install._steady("It", {"nvidia": 5, "cpu": 90}, lambda way: way, 60), Steady)
        self.assertEqual(install._steady("It", {"cpu": 5, "": 0}, lambda way: way, 60), "cpu")

    @unittest.skipIf(numpy is None, "needs numpy")
    def test_both_models_together(self):
        """The speed at the setup is the one of a device that has worked for some time."""
        clock, begin = self.clock, self.clock.now

        class Model:
            def __init__(self, *args, **more):
                pass

            def __call__(self, picture, *, bgr=True):
                clock.sleep((0.03 if clock.now - begin > 3 else 0.004) * (1 if picture.shape[1] == 280 else 2))

        job = dict(model="", labels=["person"], backend="cpu", sizes=[512], threads=0, seconds=12, distances="far.onnx", distances_on="cpu")
        with mock.patch.object(vision, "Detector", Model), mock.patch.object(vision, "Distances", Model), redirect_stdout(io.StringIO()) as out:
            sensation.runtime._measure(job)
        r = json.loads(out.getvalue())["together"]
        self.assertEqual(r, dict(distance_ms=30.0, ms=60.0, p95=90.0))

    def test_what_the_setup_keeps(self):
        """The best way, another one that is correct too, and the time that both models need together."""

        def setup(together, webgpu=(9, 7), cpu=(120, 150)):
            said = []

            def measure(model, labels, way, sizes, **more):
                times = dict(webgpu=webgpu, cpu=cpu)[way]
                return [Result(way, size, ok=True, ms=times[labels is None], same=20, total=20, plain_ms=130 if way == "webgpu" else 0) for size in sizes]

            model = Path(FOLDER.name) / "a.onnx"
            fakes = dict(fetch=lambda *_: model, model_of=lambda *_: (model, ["person"]), open_detector=mock.DEFAULT, open_distances=lambda *_: None)
            with mock.patch.multiple(install, **fakes), mock.patch.object(install.runtime, "installed", return_value=["cpu", "webgpu"]), mock.patch.object(install.runtime, "measure", measure), mock.patch.object(install.runtime, "together", return_value=together):
                return install._camera(install.Config(option="standard"), options.OPTIONS["standard"], Setup.PC, Path(FOLDER.name), said.append, said.append), " ".join(said)

        config, said = setup(dict(ms=12.0, distance_ms=10.0, p95=30.0))
        self.assertEqual((config.backend, config.ms, config.distances, config.distance_ms, config.p95), ("webgpu", 12.0, "webgpu", 10.0, 30.0))
        self.assertEqual((config.spare, config.spare_ms, config.distance_spare, config.distance_spare_ms), ("cpu", 130, "cpu", 130))
        self.assertNotIn("slow:", said)
        # Too slow for both, so somebody is warned and does not hear about what.
        for together, ms, why in ((dict(ms=100.0, distance_ms=210.0, p95=900.0), 210, "often take 900 ms"), (dict(ms=300.0, distance_ms=250.0, p95=600.0), 250, "take 550 ms"), (None, 7, "do not run together")):
            config, said = setup(together)
            self.assertEqual((config.option, config.camera, config.detector, config.distances, config.distance_ms, config.p95), ("standard", True, "", "webgpu", ms, 0))
            self.assertRegex(said, f"{why}.*So the camera warns you about things in the way, but it does not say what they are.")
            self.assertEqual("One picture takes" in said and "one of five warnings" in said, ms > 200, said)
        config, said = setup(None, webgpu=(300, 120), cpu=(310, 480))
        self.assertEqual((config.detector, config.distances, config.distance_ms, config.distance_spare, config.threads > 0), ("", "webgpu", 120, "cpu", True))
        self.assertRegex(said, "names in one picture take 300 ms.*it does not say what they are.")
        config, said = setup(None, webgpu=(30, 800), cpu=(120, 900))
        self.assertEqual((config.camera, config.detector != "", config.ms, config.distances, config.distance_ms), (True, True, 30, "", 0))
        self.assertRegex(said, "distances in one picture takes 800 ms.*So the camera names things, but it does not warn you.")
        config, said = setup(None, webgpu=(300, 800), cpu=(400, 900))
        self.assertEqual((config.option, config.camera), ("core", False))
        self.assertRegex(said, "take 300 ms.*takes 800 ms.*the option core without the camera.")


class Desktop(unittest.TestCase):
    """The voice assistant can shut a computer down. So nothing here ever starts the real one."""

    PC = Setup.PC

    def test_only_the_word_run_carries_something_out(self):
        there = Path("program")
        self.assertEqual(desktop.command(there, []), ["program", "help"], "nothing starts without a word")
        self.assertEqual(desktop.command(there, ["text"]), ["program", "text"])
        self.assertEqual(desktop.command(there, ["look", "a b.jpg", "What is it?"]), ["program", "look", "a b.jpg", "What is it?"])

    def test_the_words_reach_the_program(self):
        """With a small program instead that writes down what it got."""
        with tempfile.TemporaryDirectory() as folder:
            stub, heard = Path(folder) / "stub.py", Path(folder) / "heard.json"
            stub.write_text(f"import json, os, sys\nopen({str(heard)!r}, 'w').write(json.dumps([sys.argv[1:], os.environ['SENSATION_HOME']]))\nsys.exit(3 if 'practice' in sys.argv else 0)\n")
            start = f"""
import sys
from pathlib import Path
from sensation import cli, desktop
desktop.program = lambda folder: Path(sys.executable)
real = desktop.command
desktop.command = lambda there, words: [str(there), {str(stub)!r}, *real(there, words)[1:]]
sys.exit(cli.main(sys.argv[1:]))"""
            for words, passed, code in (((), ["help"], 0), (("practice",), ["practice"], 3), (("look", "a b.jpg", "--read"), ["look", "a b.jpg", "--read"], 0)):
                done = subprocess.run([sys.executable, "-c", start, "desktop", *words], capture_output=True, encoding="utf8", timeout=60)
                self.assertEqual((done.returncode, json.loads(heard.read_text())), (code, [passed, FOLDER.name]), done.stderr)

    def test_it_is_only_added_when_somebody_asks_for_it(self):
        out, calls = io.StringIO(), []
        with redirect_stdout(out), mock.patch.object(install, "setup", side_effect=lambda *a, **k: calls.append(("navigator", *a))), mock.patch.object(desktop, "setup", side_effect=lambda *a: calls.append("desktop")):
            for words, wanted in (
                (["setup", "--yes"], [("navigator",)]),
                (["setup", "edge", "--yes"], [("navigator", "edge")]),
                (["setup", "desktop"], ["desktop"]),
                (["setup", "desktop", "edge"], [("navigator", "edge"), "desktop"]),
            ):
                calls.clear()
                self.assertEqual((cli.main(words), calls), (0, wanted), words)
            with redirect_stderr(io.StringIO()) as err:
                self.assertEqual(cli.main(["setup", "core", "edge"]), 1)
            self.assertIn("only one", err.getvalue())

    def test_what_is_missing_is_said(self):
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(desktop, "OWN", Path(folder) / "package"):
            with self.assertRaisesRegex(install.SetupError, "not installed. Add it with: sensation setup desktop"):
                desktop.start(["practice"], folder)
            for system, why in ((replace(self.PC, os="macOS"), "does not exist for macOS"), (replace(self.PC, machine="armv7l"), "64 bit")):
                self.assertIn(why, desktop.about(system, folder))
                with self.assertRaisesRegex(install.SetupError, why):
                    desktop.setup(folder, system)
            self.assertIn("Loads up to 814 MB. Add it with", desktop.about(self.PC, folder))
            (Path(folder) / "package").mkdir()
            (Path(folder) / "package/Cargo.toml").touch()
            with mock.patch.object(desktop.shutil, "which", return_value=None), mock.patch.object(desktop.Path, "home", return_value=Path(folder)):
                with self.assertRaisesRegex(install.SetupError, "needs Rust"):
                    desktop.build(folder, self.PC)
            with mock.patch.object(desktop.shutil, "which", return_value=sys.executable), self.assertRaisesRegex(install.SetupError, "Only 100 MB"):
                desktop.build(folder, replace(self.PC, disk_mib=100))

    def test_a_build_that_fails_leaves_nothing_behind(self):
        """And everything else goes on working. The reason stays in a file."""
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(desktop, "OWN", Path(folder) / "package"), mock.patch.object(desktop, "_cargo", return_value=sys.executable):
            (Path(folder) / "package").mkdir()
            (Path(folder) / "package/Cargo.toml").touch()
            install.Config(option="edge", machine="this one").save(folder)
            with self.assertRaisesRegex(install.SetupError, "could not be built"):  # Python cannot build it, of course
                desktop.setup(folder, self.PC, say=lambda t: None)
            self.assertIsNone(desktop.program(folder))
            self.assertEqual([p.name for p in (Path(folder) / "desktop").iterdir()], ["build.txt"])
            self.assertEqual(install.Config.load(folder).option, "edge")

    def test_a_program_of_an_older_version_does_not_count(self):
        with tempfile.TemporaryDirectory() as folder, mock.patch.object(desktop, "OWN", Path(folder) / "package"):
            for version in ("1.0.0", sensation.__version__):
                self.assertIsNone(desktop.program(folder))
                there = Path(folder) / "desktop" / version / desktop.NAME
                there.parent.mkdir(parents=True)
                there.touch()
            self.assertEqual(desktop.program(folder), there)
            self.assertTrue(os.access(there, os.X_OK))
            self.assertNotIn("is installed", desktop.about(self.PC, folder), "its models are missing")
            (Path(folder) / "models/voice").mkdir(parents=True)
            (Path(folder) / "models/voice/tokens.txt").touch()
            self.assertIn("It is installed. Start: sensation desktop", desktop.about(self.PC, folder))

    def test_one_version_for_everything(self):
        repository = HERE.parent
        if not (repository / "engine/Cargo.toml").is_file():
            self.skipTest("needs the sources")
        for part in ("engine", "assistant"):
            self.assertIn(f'version = "{sensation.__version__}"', (repository / part / "Cargo.toml").read_text("utf8").splitlines()[2], part)


class Speaking(unittest.TestCase):
    class Engine:
        def __init__(self):
            self.said, self.now = [], False

        def say(self, text):
            self.said.append(text)
            self.now = True

        def stop(self):
            self.now = False

        def busy(self):
            return self.now

        def close(self):
            self.now = False

    def test_a_voice_that_ends_is_started_again(self):
        def ended(*args):
            raise OSError("The pipe is closed.")

        e, new = self.Engine(), self.Engine()
        v = Voice(e)
        e.busy, e.close, e.again = ended, ended, lambda: new
        self.assertEqual((v.busy(), v.problem), (False, ""))
        v.say("Careful, person ahead!")
        self.assertEqual((new.said, v.busy()), (["Careful, person ahead!"], True))
        # If it cannot be started again, somebody has to know that, and it is tried again later.
        last = self.Engine()
        new.busy, new.again = ended, ended
        self.assertIsNone(v.busy())
        self.assertIn("The pipe is closed", v.problem)
        v.say("Careful, car ahead!")
        v._again, v._next = lambda: last, 0
        v.say("Bus stop on the right.")
        self.assertEqual((last.said, v.problem), (["Bus stop on the right."], ""))
        v.close()
        self.assertIsNone(Voice().busy())

    @unittest.skipIf(sys.platform != "win32", "needs Windows")
    def test_the_helper_of_the_voice_ends(self):
        """Into a file, so nobody hears it."""
        try:
            v = Voice(system_voice(5, Path(FOLDER.name) / "voice.wav"))
        except OSError as e:
            self.skipTest(str(e))
        first = v._engine
        first._p.kill()
        first._p.wait()
        v.say("In 20 meters: 12 steps down.")
        self.assertEqual((v.problem, v._engine is first, v.busy() in (True, False)), ("", False, True))
        v.close()

    def test_a_warning_comes_first(self):
        """The engine decides, and the voice does it: a warning interrupts, and the rest waits."""
        e = self.Engine()
        with Navigator(map=MAP, config=install.Config(), voice=Voice(e), places=Path(FOLDER.name) / "nothing.json") as nav:
            for f in up_the_street(end=60):
                nav.fix(f)
            self.assertEqual(len(e.said), 1, "the first news of the map, and everything else waits")
            nav._do(lambda h: _native.navigator_stopped(h, 0, b"It is broken.", 13, now_ms()))
            self.assertEqual(e.said[1:], ["The part for the camera has stopped. It is broken."])
            nav.ask("Where am I?")
            e.now = False
            end = time.monotonic() + 2
            while len(e.said) < 3 and time.monotonic() < end:
                time.sleep(0.02)
            self.assertIn("Main Street", e.said[-1])


class Going(unittest.TestCase):
    """From a spoken wish to the last turn, with the map alone."""

    def test_the_way_to_a_place(self):
        with tempfile.TemporaryDirectory() as folder, Navigator(map=MAP, config=install.Config(), places=Path(folder) / "places.json") as nav:
            said = []
            nav._on_event = said.append
            self.assertIn("no position", nav.ask("Where is the pharmacy?").text)
            walk_ = list(up_the_street(start=-60, end=170))
            nav.fix(walk_[0])
            self.assertIn("do not know where your home is", nav.ask("Take me home").text)
            self.assertIn("remember this place as home", nav.ask("Hier wohne ich").text)
            self.assertIn("Which place", nav.ask("Take me there").text)
            found = nav.ask("Where is the nearest bakery?").text
            self.assertRegex(found, "^Corner Bakery, 2[12]0 meters to the northeast. To go to it, say: take me there")
            way = nav.ask("Take me there").text
            self.assertIn("then turn right into Mill Lane", way)
            self.assertIn("Corner Bakery", nav.state()["going"])
            self.assertIn("Still", nav.ask("How far is it?").text)
            for f in walk_[1:]:
                nav.fix(f)
                if any(e.text.startswith("Now turn right into Mill Lane") for e in said):
                    break
            turn = next(e for e in said if e.text.startswith("Now turn right"))
            self.assertTrue(60 < turn.degrees < 120 and turn.level == 2 and turn.pattern)
            # Whoever does not turn hears it, and gets a new way.
            for f in walk_[walk_.index(f) + 1 :]:
                nav.fix(f)
            self.assertTrue(any("You have left the way" in e.text for e in said), [e.text for e in said])
            self.assertIn("stopped the way", nav.ask("Stop the route").text)
            self.assertIn("not guiding you", nav.ask("Wie weit ist es noch?").text)
            self.assertIn("The way to home", nav.ask("Bring mich nach Hause").text)
            self.assertIn("The way to the start", nav.ask("Take me back").text)
            self.assertIn("find nothing", nav.ask("Take me to the moon base").text)
            self.assertIn("home", nav.ask("Which places do you know?").text)
            # A door is looked for with the camera and never on the map, and there is no camera here.
            self.assertEqual(nav.ask("Where is the door?").text, "I have no camera.")
            self.assertIn("Do you mean Rose Pharmacy", nav.ask("Take me to Rose Pharmacie").text)
            self.assertIn("The way to Rose Pharmacy", nav.ask("Take me there").text)
            self.assertIn("I have forgotten home", nav.ask("Forget the place home").text)
        again = Navigator(map=MAP, config=install.Config(), places=Path(FOLDER.name) / "nothing.json")
        self.assertEqual(list(again.places), [])
        again.close()

    def test_what_no_other_program_does(self):
        """A battery that gets empty is told in time, and nobody waits in silence for something that does not work here."""
        with mock.patch.object(sensation.system, "charge", return_value=(9, False)), Navigator(config=install.Config(), alone=True) as nav:
            told = next(nav.events(wait=5))
            self.assertEqual((told.kind, told.level), ("problem", 2))
            self.assertIn("9 percent left. When it is empty", told.text)
            self.assertEqual(nav.ask("Wie voll ist der Akku?").text, "The battery has 9 percent left.")
            self.assertIn("I cannot do that on a walk", nav.ask("Shut down the computer").text)


@unittest.skipIf(numpy is None, "needs numpy")
class Trial(unittest.TestCase):
    """A recorded walk compared with the marks of a person."""

    class Detector:
        names = ["person", "pole"]

        def __call__(self, picture):
            """The first pixel says how many decimeters away somebody is."""
            return [person(picture[0, 0, 0] / 10)] if picture[0, 0, 0] < 90 else []

    @staticmethod
    def measure(picture):
        return street(picture[0, 0, 0] / 10 if picture[0, 0, 0] < 90 else None)

    def walk(self):
        """Somebody comes from 8 m to 1 m, between second 2 and second 6."""
        for i in range(300):
            t = i * 40
            picture = numpy.zeros((48, 64, 3), numpy.uint8) + numpy.arange(64, dtype=numpy.uint8)[None, :, None]
            picture[0, 0] = round(10 * (8 - 7 * (t - 2000) / 4000)) if 2000 <= t < 6000 else 200
            yield t, picture

    def test_marks_and_warnings(self):
        heard, took = trial.replay(self.walk(), self.Detector(), self.measure, latency=40)
        self.assertEqual(set(took), {40})
        warnings = [h for h in heard if h.level == 3]
        self.assertTrue(warnings and all(h.name == "person" and 3 < h.seconds < 6.2 for h in warnings), heard)
        good = trial.compare([trial.Mark(6.0, "person")], heard, 0.2)
        self.assertEqual((good["announced"], good["warned"], good["missed"], good["wrong"]), (1, 1, [], []))
        self.assertGreater(good["lead"][0], 1)
        self.assertLess(good["chance"], 0.75)
        bad = trial.compare([trial.Mark(1.5, "pole"), trial.Mark(6.0, "pole")], heard, 0.2)
        self.assertEqual((bad["announced"], bad["other"], [m.seconds for m in bad["missed"]], len(bad["wrong"])), (0, 1, [1.5], len(warnings) - 1))
        self.assertIn("Missed: 0:01.5 pole.", trial.sentences(bad))
        # A computer that needs half a second for a picture warns later, and one that measures no distances never warns.
        slow = trial.compare([trial.Mark(6.0, "person")], trial.replay(self.walk(), self.Detector(), self.measure, latency=500)[0], 0.2)
        self.assertLess(slow["lead"][0] if slow["lead"] else 0, good["lead"][0])
        self.assertLess(max(h.level for h in trial.replay(self.walk(), self.Detector(), latency=40)[0]), 2)
        # A parked car at the side is not what "Careful, something ahead!" is about, although it begins like a car.
        parked = self.Detector()
        parked.names, parked.__class__ = ["car"], type("Parked", (self.Detector,), {"__call__": lambda s, p: [(0, 0.9, 0.02, 0.45, 0.25, 0.62)]})
        heard, _ = trial.replay(self.walk(), parked, self.measure, latency=40)
        self.assertEqual({h.name for h in heard if h.level > 1}, {""}, heard)
        # It was in the way, but nobody had a name for it.
        nameless = trial.compare([trial.Mark(5.0, "pole")], [trial.Heard(4.0, 3, "Careful, something ahead!", "")], 0.2)
        self.assertEqual((nameless["announced"], nameless["warned"]), (1, 1))

    def test_warning_all_the_time_is_no_success(self):
        heard = [trial.Heard(t, 3, "Careful, person ahead!", "person") for t in range(1, 60)]
        r = trial.compare([trial.Mark(20, "person"), trial.Mark(40)], heard, 1.0)
        self.assertEqual((r["announced"], r["warnings"]), (2, 59))
        self.assertGreater(r["chance"], 1.9)
        self.assertGreater(len(r["wrong"]), 50)
        r = trial.compare([trial.Mark(20, "pole")], heard, 1.0)
        self.assertEqual((r["announced"], r["other"], r["chance"]), (0, 1, 0))
        self.assertTrue(any("59.0 in a minute" in s for s in trial.sentences(r)))

    def test_a_list_of_marks(self):
        path = Path(FOLDER.name) / "marks.csv"
        path.write_text("# my way to work\n1:02.5, Tree Trunk\n\n12.4; pole\n7\n", "utf8")
        self.assertEqual(trial.read_marks(path), [trial.Mark(7.0), trial.Mark(12.4, "pole"), trial.Mark(62.5, "Tree Trunk")])
        path.write_text("pole, 12.4\n", "utf8")
        with self.assertRaisesRegex(ValueError, "Line 1 .* does not begin with a time"):
            trial.read_marks(path)


@unittest.skipIf(numpy is None, "needs numpy")
class Together(unittest.TestCase):
    """The whole way with invented pictures and a detector that knows what is in them."""

    class Detector:
        names = ["person", "door"]

        def __init__(self):
            self.boxes = []

        def __call__(self, picture):
            return self.boxes

    def make(self, **more):
        self.events, self.detector, self.pictures, self.measured = [], self.Detector(), Pictures(), street()
        more = dict(detector=self.detector, distances=lambda picture: self.measured) | more
        return Navigator(camera=self.pictures, config=install.Config(), on_event=self.events.append, fps=30, **more)

    def wait(self, test, seconds=6.0):
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            for e in list(self.events):
                if test(e):
                    return e
            time.sleep(0.02)
        self.fail(f"It did not come: {[e.text for e in self.events]}")

    def test_warning_answers_and_problems(self):
        rng = numpy.random.default_rng(1)
        picture = numpy.kron(rng.integers(0, 255, (24, 32, 3), numpy.uint8), numpy.ones((20, 20, 1), numpy.uint8))
        with self.make(map=MAP) as nav:
            for i in range(70):  # somebody comes from 8 m to 1 m in 2.3 seconds
                metres = 8 - 7 * i / 70
                self.detector.boxes, self.measured = [person(metres)], street(metres)
                self.pictures.put(picture, now_ms())
                time.sleep(0.033)
            warning = self.wait(lambda e: e.level == 3)
            self.assertEqual((warning.kind, warning.text), ("camera", "Careful, person ahead!"))
            self.assertTrue(warning.pattern)
            self.assertAlmostEqual(warning.degrees, 0, delta=3)
            self.assertLess(nav.state()["latency_p95_ms"], 150)

            self.detector.boxes, self.measured = [(1, 0.9, 0.7, 0.2, 0.9, 0.9)], street()
            for _ in range(4):
                self.pictures.put(picture, now_ms())
                time.sleep(0.05)
            self.assertIn("Door", nav.ask("What is in front of me?").text)
            self.assertIn("looking for the door", nav.ask("Finde die Tür").text)
            self.assertIn("do not know how to recognize", nav.ask("Find the unicorn").text)
            self.assertIn("no position", nav.ask("Take me to the bakery").text)

            for _ in range(60):  # a hand on the lens is not an empty street
                self.pictures.put(numpy.zeros_like(picture), now_ms())
                time.sleep(0.04)
            self.wait(lambda e: "dark or covered" in e.text)
            self.pictures.put(picture, now_ms())
            self.wait(lambda e: "sees again" in e.text)
            self.wait(lambda e: e.kind == "problem" and "no pictures" in e.text)
            self.pictures.put(picture, now_ms())
            self.wait(lambda e: "works again" in e.text)

            for f in up_the_street(end=85):
                nav.fix(f)
            self.assertIn("Main Street", nav.ask("Wo bin ich?").text)
            self.assertIn("Mill Lane", nav.ask("What comes next?").text)
            for text in ("Can I cross the street now?", "Is the way clear?", "Ist die Straße frei?", "Kann ich jetzt rüber?"):
                self.assertIn("I cannot tell", nav.ask(text).text)
            off = nav.ask("Shut down the computer")
            self.assertEqual((off.text, off.proposal.tool, off.proposal.status), ("", "shutdown", "confirm"))

    def test_a_computer_that_has_no_time_for_names(self):
        picture = numpy.random.default_rng(8).integers(0, 255, (48, 64, 3), numpy.uint8)
        with self.make(detector=False) as nav:
            for metres in (4.0, 3.4, 2.8, 2.2, 1.8, 1.4, *[1.2] * 12):  # it stops, and after a second the answer knows that
                self.measured = street(metres)
                self.pictures.put(picture, now_ms())
                time.sleep(0.1)
            e = self.wait(lambda e: e.level == 3)
            self.assertEqual((e.kind, e.text, nav.state()["warns"]), ("camera", "Careful, something ahead!", True))
            self.assertRegex(nav.ask("What is in front of me?").text, "[Ss]omething.*1 meter")
            self.assertIn("do not know how to recognize", nav.ask("Find the door").text)
            self.assertFalse([e.text for e in self.events if e.kind == "problem"])

    def test_a_broken_part_is_heard(self):
        """And it is started again. Until it works, an old picture is no answer."""
        works = []
        broken = lambda picture: street() if works else 1 / 0
        broken.names = ["person"]
        picture = numpy.random.default_rng(3).integers(0, 255, (48, 64, 3), numpy.uint8)
        with self.make(detector=broken):
            self.pictures.put(picture)
            self.wait(lambda e: "camera has stopped" in e.text)
        with self.make(distances=broken) as nav:
            self.pictures.put(picture)
            e = self.wait(lambda e: "camera has stopped" in e.text)
            self.assertEqual((e.kind, e.level, nav.state()["warns"]), ("problem", 3, False))
            self.assertIn("I have no picture", nav.ask("What is in front of me?").text)
            works.append(1)
            end = time.monotonic() + 6
            while time.monotonic() < end and not any("camera works again" in e.text for e in self.events):
                self.pictures.put(picture)
                time.sleep(0.05)
            self.assertIn("recognize nothing", nav.ask("What is in front of me?").text)
            self.assertTrue(nav.state()["warns"], [e.text for e in self.events])

    def test_a_model_that_hangs_is_heard(self):
        picture, hangs = numpy.random.default_rng(6).integers(0, 255, (48, 64, 3), numpy.uint8), threading.Event()
        with self.make(distances=lambda picture: street() if not self.events and hangs.wait(8) else street()) as nav:
            self.pictures.put(picture, now_ms())
            e = self.wait(lambda e: "does not answer" in e.text)
            self.assertEqual((e.kind, e.level, nav.state()["warns"]), ("problem", 3, False))
            hangs.set()
            self.wait(lambda e: "camera works again" in e.text)

    def test_a_voice_that_ends_does_not_stop_the_camera(self):
        class Engine(Speaking.Engine):
            def busy(self):
                raise OSError("Invalid argument")

        picture = numpy.random.default_rng(5).integers(0, 255, (48, 64, 3), numpy.uint8)
        with self.make(voice=Voice(Engine())) as nav:
            for metres in (None, 1.4, 1.4, 1.4):
                self.measured = street(metres)
                self.pictures.put(picture, now_ms())
                time.sleep(0.06)
            self.wait(lambda e: e.text == "Careful, something ahead!")
            e = self.wait(lambda e: "voice has stopped" in e.text)
            self.assertEqual((e.kind, e.level, len([e for e in self.events if "voice" in e.text])), ("problem", 3, 1))
            self.assertIn("no position" if nav.guide else "no map", nav.ask("Where am I?").text)

    def test_a_computer_that_is_too_slow_says_so(self):
        """And not that it does not see the ground."""
        picture = numpy.random.default_rng(7).integers(0, 255, (48, 64, 3), numpy.uint8)

        def slowly(picture):
            time.sleep(FRESH / 1000 + 0.1)
            return street(3)

        with self.make(distances=slowly) as nav:
            end = time.monotonic() + 7
            while time.monotonic() < end and nav.state()["pictures"] < 6:
                self.pictures.put(picture, now_ms())
                time.sleep(0.05)
            self.assertEqual([e.text for e in self.events if e.kind == "problem"], ["This computer is too slow now, so I cannot warn you."])
            self.assertFalse(nav.state()["warns"])

    def test_silence_must_not_sound_like_safety(self):
        """Without distances, and if no ground is visible for some time, somebody has to know that no warnings come."""
        picture = numpy.random.default_rng(4).integers(0, 255, (48, 64, 3), numpy.uint8)
        with self.make(distances=False) as nav:
            e = self.wait(lambda e: "does not warn you" in e.text)
            self.assertEqual((e.kind, e.level, nav.state()["warns"]), ("status", 2, False))
        with self.make() as nav:
            self.measured = numpy.full((126, 168), 1.5)  # a wall, or the sky

            def look(seconds, until):
                end = time.monotonic() + seconds
                while time.monotonic() < end and not any(until in e.text for e in self.events):
                    self.pictures.put(picture, now_ms())
                    time.sleep(0.04)
                return time.monotonic() - end + seconds

            self.assertGreater(look(6, "cannot warn you"), 2.5)
            self.assertEqual(self.wait(lambda e: "do not see the ground" in e.text).level, 2)
            self.measured = street()
            self.pictures.put(picture, now_ms())
            self.wait(lambda e: "see the ground again" in e.text)
            self.assertEqual((nav.state()["warns"], len([e for e in self.events if "ground" in e.text])), (True, 2))
            # Somebody walks to a wall until it hides the ground. That is said at once, and then why no more warnings come.
            self.measured = numpy.minimum(street(), 2.5)
            self.measured[:, :] = 2.5
            self.events.clear()
            look(6, "Careful, something ahead!")
            self.assertLess(look(4, "cannot warn you"), 2.5)


def run(*args, text=None):
    command = [sys.executable, "-m", "sensation", *map(str, args)]
    done = subprocess.run(command, input=text, capture_output=True, encoding="utf8", timeout=60, env={**os.environ, "PYTHONIOENCODING": "utf8"})
    if done.returncode:
        raise AssertionError(f"{args}: {done.stderr}")
    return done.stdout


class CommandLine(unittest.TestCase):
    def test_commands(self):
        self.assertEqual(run("--version").strip(), sensation.__version__)
        for ready, last in ((False, "Nothing is set up yet"), (True, "Installed: core")):
            (Path(FOLDER.name) / "setup.json").unlink(missing_ok=True)
            if ready:
                install.Config(machine="this one").save()
            lines = run("check").splitlines()
            for name in ("Option core", "Extra desktop", "Recommended for this computer", last):
                self.assertEqual(sum(line.startswith(name) for line in lines), 1, name)
        found = json.loads(run("check", "--json"))
        self.assertTrue(found["options"][found["recommended"]]["possible"])
        self.assertEqual(json.loads(run("ask", "--json", "Where am I?"))["tool"], "where")
        self.assertIn("village", run("map"))

    def test_as_a_part_of_another_program(self):
        """Positions and questions come in and events go out, one JSON object in each line."""
        lines = [json.dumps({"fix": [f.lat, f.lon, f.accuracy, f.time]}) for f in up_the_street(end=85)]
        install.Config(machine="this one").save()
        out = run("walk", "--json", "--camera", "none", "--gps", "none", "--map", "village", text="\n".join([*lines, '{"ask": "Where am I?"}', "not a command", "quit"]) + "\n")
        events = [json.loads(line) for line in out.splitlines()]
        self.assertIn("Now on Main Street.", [e.get("text") for e in events])
        self.assertTrue(any(e["kind"] == "answer" and "Main Street" in e["text"] for e in events))
        self.assertEqual(events[-1]["kind"], "state")

    def test_a_start_without_a_keyboard(self):
        """Whoever does not answer gets the recommended option. A screen reader reads everything itself."""
        reading, writing = os.pipe()
        with os.fdopen(reading, encoding="utf8") as stream, os.fdopen(writing, "w", encoding="utf8") as hand, mock.patch.object(sys, "stdin", stream), redirect_stdout(io.StringIO()):
            keyboard = cli.Keyboard()
            self.assertEqual(keyboard.ask("Which one? ", 0.2), "")
            hand.write("edge\nWhere am I?\n")
            hand.flush()
            self.assertEqual((keyboard.ask("Which one? ", 5), next(iter(keyboard))), ("edge\n", "Where am I?\n"))
            hand.close()
            for _ in range(2):
                with self.assertRaises(EOFError):
                    keyboard.ask("And now? ", 5)
            self.assertEqual(list(keyboard), [])
        for quiet, reader, speaks in ((False, False, True), (True, False, False), (False, True, False)):
            with mock.patch.object(cli, "screen_reader", return_value=reader), mock.patch.object(cli, "Aloud") as voice, mock.patch.object(install, "setup") as setup:
                cli._set_up("edge", quiet=quiet, wait=60)
                self.assertEqual((setup.call_args.kwargs["aloud"], voice.called), (voice.return_value if speaks else None, speaks))
        self.assertIn(sensation.system.screen_reader(), (True, False))

    def test_a_start_that_fails_is_heard(self):
        """Without a screen nobody reads an error. If the packages are gone, the setup of the same option runs again."""

        class Engine:
            heard = []

            def say(self, text):
                self.heard.append(text)

            def busy(self):
                return False

            def close(self):
                pass

        install.Config(option="edge", detector="nano", machine="this one").save()
        out, err = io.StringIO(), io.StringIO()
        with redirect_stdout(out), redirect_stderr(err), mock.patch("sensation.voice.system_voice", return_value=Engine()):
            with mock.patch.object(cli, "screen_reader", return_value=False), mock.patch.object(install, "missing", return_value=["onnxruntime>=1.20,<2"]), mock.patch.object(install, "setup", side_effect=install.SetupError("There is no connection.")) as setup:
                self.assertEqual((cli.main(["walk", "--quiet"]), Engine.heard), (1, []))
                self.assertIn("because this Python does not have onnxruntime.", out.getvalue())
                before = out.getvalue()
                self.assertEqual((cli.main(["--json"]), Engine.heard, out.getvalue()), (1, [], before))
                self.assertEqual((cli.main([]), Engine.heard), (1, ["There is no connection."]))
                self.assertEqual({c.args for c in setup.call_args_list}, {("edge",)})
            with mock.patch.dict(sys.modules, {"cv2": None}):
                self.assertEqual(cli.main(["look", "street.jpg"]), 1)
            self.assertIn("The package cv2 is missing. Please run: sensation setup", err.getvalue())
            install.Config(machine="this one").save()
            self.assertEqual(cli.main(["walk", "--camera", "0", "--quiet"]), 1)
            self.assertIn("The option core has no camera", err.getvalue())

    def test_the_doctor(self):
        """Every part is looked at, and a problem comes with what to do about it. Uses no camera and no voice here."""

        def ask(config, **more):
            how = dict(camera="none", gps="none", map=MAP, voice=False) | more
            return [text for works, text in doctor.look_into(config, FOLDER.name, **how) if not works], how

        with mock.patch.object(doctor, "probe", return_value=Setup.PC):
            self.assertEqual(ask(None)[0], ["Nothing is set up yet. Please run: sensation setup"])
            self.assertEqual(ask(install.Config(machine=Setup.PC.key()))[0], [], "the map alone needs nothing else")
            self.assertIn("cannot be used", ask(install.Config(machine=Setup.PC.key()), map="atlantis")[0][0])
            ready = install.Config(option="edge", detector="nano", size=416, backend="cpu", ms=40, distances="cpu", machine="another one")
            with mock.patch.object(install, "missing", return_value=["numpy>=1.24"]):
                self.assertEqual(ask(ready)[0], ["This Python does not have numpy. Please run: sensation setup"])
            with mock.patch.object(install, "missing", return_value=[]):
                said = ask(ready)[0]
                self.assertTrue("has changed" in said[0] and "nano is missing or damaged" in said[1], said)
            warns = install.Config(option="edge", distances="cpu", machine=Setup.PC.key())
            broken = [Result("cpu", 384, same=3, total=100)]
            with mock.patch.object(install, "missing", return_value=[]), mock.patch.object(doctor.runtime, "measure", return_value=broken):
                every = [text for works, text in doctor.look_into(warns, FOLDER.name, camera="none", gps="none", map=MAP, voice=False)]
                self.assertTrue("has no names for things" in every[0] and "distances gives wrong results" in every[1], every)
            with mock.patch.object(doctor.walk, "positions") as positions_, mock.patch.object(doctor.time, "monotonic", side_effect=[0, 1, 99]):
                positions_.return_value.next.return_value, positions_.return_value.problem = None, "There is no receiver."
                self.assertEqual(ask(install.Config(machine=Setup.PC.key()), gps="auto")[0], ["There is no position. There is no receiver."])
        usual = lambda ms, **more: doctor._speed("It", 40, Result("cpu", 416, **{"ok": True, "ms": ms} | more))
        self.assertEqual([usual(60)[0], usual(101)[0], usual(40, ok=False)[0], usual(0, error="no driver")[0]], [True, False, False, False])
        self.assertIn("hot", usual(101)[1])
        code = "import sys; from sensation import cli; sys.exit(cli.main(['doctor', '--camera', 'none', '--gps', 'none', '--quiet', '--map', sys.argv[1]]))"
        install.Config(machine=probe(FOLDER.name).key()).save()
        done = subprocess.run([sys.executable, "-c", code, str(MAP)], capture_output=True, encoding="utf8", timeout=60)
        starts = ["The voice assistant for the desktop starts."] if desktop.program(FOLDER.name) else []  # some packages bring it
        self.assertEqual((done.returncode, done.stdout.splitlines()), (0, ["The map of Test Village is from 2026-12-27.", *starts, "Everything works."]), done.stderr)

    def test_no_model_is_asked_about_safety(self):
        """Not with sensation look either, and not in another program that uses the model for questions alone."""
        from sensation.questions import Eye

        eye = Eye(FOLDER.name)
        for question in ("Is the light green?", "Kann ich jetzt über die Straße gehen?", "Is a car coming?"):
            self.assertTrue(eye.ask(None, question).startswith("I cannot tell"), question)

    def test_errors_are_sentences(self):
        for args in (("replay", "nowhere", "walk.gpx"), ("look", "none.jpg")):
            done = subprocess.run([sys.executable, "-m", "sensation", *args], capture_output=True, encoding="utf8", timeout=60)
            self.assertEqual(done.returncode, 1)
            self.assertNotIn("Traceback", done.stderr)
            self.assertTrue(done.stderr.strip().endswith((".", "nowhere", "setup")), done.stderr)


if __name__ == "__main__":
    unittest.main()
