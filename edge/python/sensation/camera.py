"""The newest picture of a camera. Whatever could not be looked at in time is thrown away, so nothing ever queues up."""

import os
import threading
import time


def now_ms() -> int:
    """The clock for pictures and tracks. It never runs backwards."""
    return time.perf_counter_ns() // 1_000_000  # time.monotonic stands still for 15 ms on Windows with an older Python


class Pictures:
    """A place for one picture. A program with a camera of its own calls put(), the navigator calls newest()."""

    problem = None
    finished = False

    def __init__(self):
        self._new = threading.Condition()
        self._shot = None

    def put(self, picture, captured_ms=None):
        """picture has the form (height, width, 3), blue first as in OpenCV. captured_ms is now_ms() at the moment of capture."""
        with self._new:
            self._shot = (now_ms() if captured_ms is None else captured_ms, picture)
            self._new.notify_all()

    def newest(self, after=-1, wait=1.0):
        """(captured_ms, picture) of the newest picture after this moment, or None."""
        with self._new:
            self._new.wait_for(lambda: self.finished or self._shot is not None and self._shot[0] > after, wait)
            return self._shot if self._shot is not None and self._shot[0] > after else None

    def close(self):
        with self._new:
            self.finished = True
            self._new.notify_all()


class Camera(Pictures):
    """Reads a camera (0, 1, ...), a stream (http, rtsp) or a recorded video on a thread of its own.

    A video plays with its own speed, and pictures that come too late are left out, as with a real camera."""

    def __init__(self, source=0, *, width=1280, height=720):
        super().__init__()
        os.environ.setdefault("OPENCV_VIDEOIO_MSMF_ENABLE_HW_TRANSFORMS", "0")  # opens many times faster on Windows
        import cv2

        self._cv2, self._size, self._stop = cv2, (width, height), threading.Event()
        self.source = int(source) if str(source).isdigit() else str(source)
        self.recorded = isinstance(self.source, str) and os.path.isfile(self.source)
        self._thread = threading.Thread(target=self._read, name="camera", daemon=True)
        self._thread.start()

    def _read(self):
        cv2, name = self._cv2, f"camera {self.source}" if isinstance(self.source, int) else "video"
        while not self._stop.is_set():
            video = cv2.VideoCapture(self.source)
            if not self.recorded:
                video.set(cv2.CAP_PROP_FRAME_WIDTH, self._size[0])
                video.set(cv2.CAP_PROP_FRAME_HEIGHT, self._size[1])
                video.set(cv2.CAP_PROP_BUFFERSIZE, 1)
            if not video.isOpened():
                self.problem = f"I cannot open the {name}."
            step = 1 / (video.get(cv2.CAP_PROP_FPS) or 30) if self.recorded else 0
            start, count = time.monotonic(), 0
            while video.isOpened() and not self._stop.is_set():
                late = time.monotonic() - start - count * step if self.recorded else 0
                count += 1
                if self.recorded and late > step:
                    if not video.grab():
                        break
                    continue
                ok, picture = video.read()
                if not ok:
                    self.problem = f"The {name} gives no pictures any more."
                    break
                if self.recorded and late < 0:
                    self._stop.wait(-late)
                self.problem = None
                self.put(picture)
            video.release()
            if self.recorded:
                break
            self._stop.wait(3)
        super().close()

    def close(self):
        self._stop.set()
        super().close()
        self._thread.join(3)
