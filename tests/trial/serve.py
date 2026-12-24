#!/usr/bin/env python3
"""Serve website/ with the fake engine of the trial, for the tests and for trying it by hand.

    python tests/trial/serve.py 8130                 # then http://localhost:8130/?fake=slow
    python tests/trial/serve.py 8130 --real-engine   # website/ as it is published

A browser gives the microphone to https and to localhost only. From an Android phone or
emulator, `adb reverse tcp:8130 tcp:8130` makes this server its localhost.
"""

import argparse
import functools
from http.server import SimpleHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

FAKE = Path(__file__).with_name("fake-engine.js")
WEBSITE = Path(__file__).resolve().parents[2] / "website"


class Handler(SimpleHTTPRequestHandler):
    fake = True

    def translate_path(self, path: str) -> str:
        if self.fake and path.partition("?")[0] == "/try/engine.js":
            return str(FAKE)
        return super().translate_path(path)

    def end_headers(self) -> None:
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def log_message(self, *args) -> None:
        pass


def server(port: int = 0, fake: bool = True) -> ThreadingHTTPServer:
    handler = type("Handler", (Handler,), {"fake": fake})
    return ThreadingHTTPServer(("127.0.0.1", port), functools.partial(handler, directory=str(WEBSITE)))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("port", type=int)
    parser.add_argument("--real-engine", action="store_true")
    options = parser.parse_args()
    server(options.port, fake=not options.real_engine).serve_forever()
