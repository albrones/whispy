"""A headless Chrome driven over its debugging pipe, with the standard library only.

Enough for the trial of the home page: open a page, run JavaScript, press keys and fingers,
answer for the microphone, list the requests, take a picture.
"""

import array
import base64
import json
import math
import os
import select
import shutil
import subprocess
import tempfile
import time
import wave
from pathlib import Path

MAC_CHROME = Path("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")


def find() -> str | None:
    if MAC_CHROME.exists():
        return str(MAC_CHROME)
    return next(filter(None, map(shutil.which, ("google-chrome", "google-chrome-stable", "chromium"))), None)


def voice(path: Path, rate: int = 48000) -> None:
    """Two seconds of a hum that comes and goes four times a second, as syllables do."""
    samples = array.array("h")
    for i in range(2 * rate):
        t = i / rate
        hum = sum(math.sin(2 * math.pi * 140 * k * t) / k for k in range(1, 9))
        samples.append(int(7000 * hum * (0.55 + 0.45 * math.sin(2 * math.pi * 4 * t))))
    with wave.open(str(path), "wb") as file:
        file.setnchannels(1)
        file.setsampwidth(2)
        file.setframerate(rate)
        file.writeframes(samples.tobytes())


class Chrome:
    """One browser, one page at a time. Its microphone plays `voice()`, over and over."""

    def __init__(self):
        self._profile = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        sound = Path(self._profile.name) / "voice.wav"
        voice(sound)
        to_chrome, self._write = os.pipe()
        self._read, from_chrome = os.pipe()

        def wire():  # Chrome reads its orders on 3 and answers on 4
            theirs = os.dup(to_chrome), os.dup(from_chrome)
            high = [os.dup2(fd, 20 + i) for i, fd in enumerate(theirs)]
            os.dup2(high[0], 3)
            os.dup2(high[1], 4)

        flags = ["--headless=new", "--remote-debugging-pipe", "--no-first-run", "--no-sandbox", "--mute-audio"]
        flags += ["--use-fake-device-for-media-stream", f"--user-data-dir={self._profile.name}"]
        flags.append(f"--use-file-for-fake-audio-capture={sound}")
        self._process = subprocess.Popen(
            [find(), *flags, "about:blank"],
            preexec_fn=wire,
            close_fds=False,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        os.close(to_chrome)
        os.close(from_chrome)
        self._buffer = b""
        self._last_id = 0
        self._session = None
        self._context = None
        self.events: list[dict] = []

    def close(self) -> None:
        self._process.kill()
        self._process.wait()
        os.close(self._write)
        os.close(self._read)
        self._profile.cleanup()

    # --- the protocol ---

    def _receive(self, timeout: float) -> dict | None:
        while b"\0" not in self._buffer:
            if not select.select([self._read], [], [], timeout)[0]:
                return None
            data = os.read(self._read, 1 << 16)
            if not data:
                raise RuntimeError("Chrome is gone")
            self._buffer += data
        message, _, self._buffer = self._buffer.partition(b"\0")
        return json.loads(message)

    def send(self, method: str, browser: bool = False, **params) -> dict:
        self._last_id += 1
        order = {"id": self._last_id, "method": method, "params": params}
        if self._session and not browser:
            order["sessionId"] = self._session
        os.write(self._write, json.dumps(order).encode() + b"\0")
        while True:
            message = self._receive(20)
            if message is None:
                raise TimeoutError(method)
            if message.get("id") == self._last_id:
                if "error" in message:
                    raise RuntimeError(f"{method}: {message['error']['message']}")
                return message["result"]
            self.events.append(message)

    # --- the page ---

    def open(self, url: str, microphone: str = "granted", phone: bool = False, calm: bool = False, width: int = 1280):
        """A new visitor: nothing stored, and `microphone` "granted", "denied" or "prompt"."""
        origin = "/".join(url.split("/")[:3])
        if self._context:  # with its microphone and its workers
            self.send("Target.disposeBrowserContext", browser=True, browserContextId=self._context)
        context = self._context = self.send("Target.createBrowserContext", browser=True)["browserContextId"]
        self.send(
            "Browser.setPermission",
            browser=True,
            permission={"name": "microphone"},
            setting=microphone,
            origin=origin,
            browserContextId=context,
        )
        target = self.send("Target.createTarget", browser=True, url="about:blank", browserContextId=context)["targetId"]
        self._session = self.send("Target.attachToTarget", browser=True, targetId=target, flatten=True)["sessionId"]
        self.events = []
        for domain in ("Page", "Runtime", "Network"):
            self.send(f"{domain}.enable")
        size = {"width": 390, "height": 844, "deviceScaleFactor": 2, "mobile": True}
        if not phone:
            size = {"width": width, "height": 900, "deviceScaleFactor": 1, "mobile": False}
        self.send("Emulation.setDeviceMetricsOverride", **size)
        self.send("Emulation.setTouchEmulationEnabled", enabled=phone)
        motion = {"name": "prefers-reduced-motion", "value": "reduce" if calm else "no-preference"}
        self.send("Emulation.setEmulatedMedia", features=[motion])
        self.send("Page.navigate", url=url)
        self.until("document.readyState === 'complete'")

    def js(self, expression: str):
        result = self.send("Runtime.evaluate", expression=expression, returnByValue=True, awaitPromise=True)
        if "exceptionDetails" in result:
            raise RuntimeError(result["exceptionDetails"]["exception"].get("description", expression))
        return result["result"].get("value")

    def until(self, expression: str, seconds: float = 10):
        """The value of `expression` once it is true."""
        end = time.monotonic() + seconds
        while time.monotonic() < end:
            try:
                value = self.js(expression)
            except RuntimeError:  # the page is changing
                value = None
            if value:
                return value
            time.sleep(0.03)
        raise AssertionError(f"never true: {expression}")

    def _centre(self, selector: str) -> dict:
        self.js(f"document.querySelector({selector!r}).scrollIntoView({{block: 'nearest', behavior: 'instant'}})")
        box = f"document.querySelector({selector!r}).getBoundingClientRect()"
        return self.js(f"(({{x, y, width, height}}) => ({{x: x + width / 2, y: y + height / 2}}))({box})")

    def press(self, selector: str) -> None:
        self._at = self._centre(selector)
        self.send("Input.dispatchMouseEvent", type="mousePressed", button="left", clickCount=1, **self._at)

    def release(self) -> None:
        self.send("Input.dispatchMouseEvent", type="mouseReleased", button="left", clickCount=1, **self._at)

    def click(self, selector: str) -> None:
        self.press(selector)
        self.release()

    def touch(self, selector: str | None) -> None:
        """A finger on `selector`, or lifted when there is none."""
        points = [self._centre(selector)] if selector else []
        self.send("Input.dispatchTouchEvent", type="touchStart" if points else "touchEnd", touchPoints=points)

    def key(self, kind: str, code: str, key: str, modifiers: int = 0, text: str = "") -> None:
        """`kind` is "rawKeyDown", "keyDown" with its `text`, or "keyUp"; `modifiers` 1 Alt, 2 Ctrl, 4 Meta, 8 Shift."""
        number = {"Space": 32, "Enter": 13, "AltRight": 18, "ControlRight": 17, "KeyC": 67, "KeyA": 65}[code]
        self.send(
            "Input.dispatchKeyEvent",
            type=kind,
            code=code,
            key=key,
            modifiers=modifiers,
            text=text,
            windowsVirtualKeyCode=number,
        )

    def requests(self) -> list[dict]:
        """Every request since open()."""
        self.js("1")  # what is waiting in the pipe
        return [e["params"]["request"] for e in self.events if e["method"] == "Network.requestWillBeSent"]

    def errors(self) -> list[str]:
        self.js("1")
        thrown = [e["params"]["exceptionDetails"] for e in self.events if e["method"] == "Runtime.exceptionThrown"]
        return [t.get("exception", {}).get("description", t["text"]) for t in thrown]

    def picture(self, path: Path) -> None:
        path.write_bytes(base64.b64decode(self.send("Page.captureScreenshot", format="png")["data"]))
