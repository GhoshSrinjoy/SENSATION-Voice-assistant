"""Run against the installed Python wheel."""

import unittest
from sensation import Sensation


class TestPackage(unittest.TestCase):
    def test_api(self):
        with Sensation(ram_mib=32) as s:
            self.assertEqual(s.profile, "compact")
            self.assertEqual(s.width, 320)
            self.assertEqual(s.route("Turn off the computer").status, "confirm")
            self.assertEqual(s.route("Turn off the light").tool, "none")
            self.assertEqual(s.route("Wie spät ist es?").tool, "time")
            self.assertEqual(s.route("Type Schöne Grüße!").argument, "Schöne Grüße!")
            x = (1, 0.95, 0.1, 0.1, 0.3, 0.7)
            a = s.track(200, 195, [x])[0]
            b = s.track(230, 225, [x])[0]
            self.assertEqual(a.id, b.id)
            self.assertEqual(b.observations, 2)
            self.assertAlmostEqual(a.xyxy[2], 0.3)
            self.assertEqual(a.class_id, 1)
            with self.assertRaisesRegex(ValueError, "Stale"):
                s.track(501, 300, [x])
            with self.assertRaisesRegex(ValueError, "Future"):
                s.track(500, 501, [x])
            with self.assertRaisesRegex(ValueError, "Invalid"):
                s.track(503, 500, [(1, float("nan"), *x[2:])])
            self.assertEqual(s.track(510, 505, []), [])
            s.reset()
            self.assertNotEqual(a.id, s.track(1, 1, [x])[0].id)
        with self.assertRaises(RuntimeError):
            s.route("time")
        s.close()

    def test_invalid_args(self):
        with self.assertRaises(ValueError):
            Sensation(fps=0)
        with self.assertRaises(OSError):
            Sensation("no-such-directory")


if __name__ == "__main__":
    unittest.main()
