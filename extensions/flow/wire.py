"""The extension protocol's wire, extension side.

Frames as the kernel's : a ready
line, then length-prefixed JSON envelopes with binary attachments. Both
sides send requests: the host's arrive here and are handled one at a
time on the main thread (so a handler may itself ask the host, and wait,
while the reader thread keeps reading); answers to ours resolve waiting
calls; events go out from any thread.

Standard library only (the app may run this with /usr/bin/python3, 3.9).
"""

from __future__ import annotations

import json
import os
import queue
import struct
import sys
import threading
from typing import Any, Callable, Dict, Iterable, List, Optional, Tuple

#: The host's name where a user reads it: what ``extension.hello`` names it
#: (``app``), "cad" until the host has said.
APP = "CAD"

PROTOCOL_VERSION = 2
READY = "EXTENSION_READY"
_LEN = struct.Struct("<I")
MAX_HEADER = 64 * 1024 * 1024


class Closed(Exception):
    """The host closed the pipe: the app quit or crashed."""


# the id of the refusal when the host did not answer in time
NO_ANSWER = "no-answer"


class RpcError(Exception):
    """Answered to the host as an error envelope (a plain-words message).
    ``id``: which of the app's messages a refusal of the host's is (or NO_ANSWER),
    to tell one from another by: the wording may change."""

    def __init__(self, message: str, code: int = -32602, id: Optional[str] = None):
        super().__init__(message)
        self.code = code
        self.id = id


class Refusal(RpcError):
    """What the host asked cannot be done: answered as the view with ``refusal``, which the host
    shows by the control that asked. ``title``: a few words ("Unable to play
    the phugoid"); ``reason``: why; ``todo``: what to do, only when there
    is something honest to say; ``on``: what it answers, when not what the
    request named (``asked``)."""

    def __init__(self, title: str, reason: str, todo: Optional[str] = None, on: Optional[dict] = None):
        super().__init__(reason)
        self.title = title
        self.reason = reason
        self.todo = todo
        self.on = on

    def to_json(self, on: Optional[dict] = None) -> dict:
        out: Dict[str, Any] = {"title": self.title, "reason": self.reason}
        if self.todo:
            out["todo"] = self.todo
        named = self.on if self.on is not None else on
        if named is not None:
            out["on"] = named
        return out


def asked(method: str, params: dict) -> Optional[dict]:
    """What a request asks, as a refusal of it names it (``Refusal.on``): a
    button by its panel's node, its action and args; a field by its node
    and id; New and Add as the bar's buttons (``new``, ``add`` with
    ``{kind}``); a row's Run or Stop, and the other verbs, by the node."""
    if method == "mode.action":
        return {"node": params.get("node"), "action": params.get("action"), "args": params.get("args")}
    if method == "mode.input":
        return {"node": params.get("node"), "input": params.get("id")}
    if method in ("mode.new", "mode.add"):
        return {"action": method[len("mode."):], "args": {"kind": params.get("kind")}}
    if "node" in params:
        return {"node": params.get("node")}
    return None


def unforeseen(name: str) -> str:
    """What a request that failed with a bug says: a sentence in the
    extension's name, never Python's words."""
    return "%s was unable to do that" % (name or "The extension")


def python_words(e: BaseException) -> str:
    """What Python said of an exception, one line ("AttributeError:
    'NoneType' object has no attribute 'get'"), for Details."""
    import traceback

    return "".join(traceback.format_exception_only(type(e), e)).strip()


def attachment(name: str, dtype: str, shape: List[int], data: bytes) -> Tuple[dict, bytes]:
    return ({"name": name, "dtype": dtype, "shape": shape, "len": len(data)}, data)


class Peer:
    """One connection to the host over two file descriptors."""

    def __init__(self, rfd: int, wfd: int) -> None:
        self.rfd = rfd
        self.wfd = wfd
        self._write = threading.Lock()
        self._next = 1
        self._pending: Dict[int, "queue.Queue[Tuple[dict, List[bytes]]]"] = {}
        self._pending_lock = threading.Lock()
        self.requests: "queue.Queue[Optional[Tuple[dict, List[bytes]]]]" = queue.Queue()
        self.closed = threading.Event()

    @staticmethod
    def claim_stdio() -> "Peer":
        """Takes the process's stdin and stdout for frames and points
        fd 1 (and ``print``) at stderr, so nothing else can corrupt them."""
        wfd = os.dup(1)
        rfd = os.dup(0)
        os.dup2(2, 1)
        sys.stdout = sys.stderr
        devnull = os.open(os.devnull, os.O_RDONLY)
        os.dup2(devnull, 0)
        os.close(devnull)
        return Peer(rfd, wfd)

    # -- frames ----------------------------------------------------------

    def _read_exact(self, n: int) -> bytes:
        chunks = []
        left = n
        while left > 0:
            chunk = os.read(self.rfd, min(left, 1 << 20))
            if not chunk:
                raise Closed()
            chunks.append(chunk)
            left -= len(chunk)
        return b"".join(chunks)

    def read_frame(self) -> Tuple[dict, List[bytes]]:
        (n,) = _LEN.unpack(self._read_exact(4))
        if n > MAX_HEADER:
            raise ValueError("header too large: %d" % n)
        header = json.loads(self._read_exact(n).decode("utf-8"))
        blobs = [self._read_exact(int(m["len"])) for m in header.get("attachments") or []]
        return header, blobs

    def write_frame(self, header: dict, blobs: Iterable[bytes] = ()) -> None:
        blobs = [bytes(b) for b in blobs]
        body = json.dumps(header, separators=(",", ":")).encode("utf-8")
        data = _LEN.pack(len(body)) + body + b"".join(blobs)
        with self._write:
            view = memoryview(data)
            while view:
                try:
                    n = os.write(self.wfd, view)
                except BrokenPipeError:
                    raise Closed()
                view = view[n:]

    def ready(self) -> None:
        """The ready line, before the first frame."""
        os.write(self.wfd, ("%s %d\n" % (READY, PROTOCOL_VERSION)).encode())

    # -- reading ----------------------------------------------------------

    def start_reader(self) -> None:
        """Reads frames on a thread: answers to waiting calls, the host's
        requests to ``requests`` (None when the pipe closes)."""
        threading.Thread(target=self._reader, name="wire-reader", daemon=True).start()

    def _reader(self) -> None:
        try:
            while True:
                header, blobs = self.read_frame()
                kind = header.get("type")
                if kind in ("response", "error"):
                    with self._pending_lock:
                        q = self._pending.pop(header.get("id"), None)
                    if q is not None:
                        q.put((header, blobs))
                elif kind == "request":
                    self.requests.put((header, blobs))
        except (Closed, OSError, ValueError):
            pass
        finally:
            self.closed.set()
            with self._pending_lock:
                waiting = list(self._pending.values())
                self._pending.clear()
            for q in waiting:
                q.put(({"type": "error", "error": {"message": "closed"}}, []))
            self.requests.put(None)

    # -- sending ----------------------------------------------------------

    def respond(self, rid: int, result: Any, attachments: Iterable[Tuple[dict, bytes]] = ()) -> None:
        attachments = list(attachments)
        self.write_frame(
            {"type": "response", "id": rid, "result": result,
             "attachments": [m for m, _ in attachments]},
            [b for _, b in attachments],
        )

    def respond_error(self, rid: int, message: str, code: int = -32602, raw: Optional[str] = None) -> None:
        """An error envelope: ``message`` in the user's words, ``raw``
        (what Python said) in ``data.raw``, for the Details the host shows
        on request."""
        error: Dict[str, Any] = {"code": code, "message": message}
        if raw:
            error["data"] = {"raw": raw}
        self.write_frame({"type": "error", "id": rid, "error": error})

    def notify(self, event: str, params: Any, attachments: Iterable[Tuple[dict, bytes]] = ()) -> None:
        attachments = list(attachments)
        try:
            self.write_frame(
                {"type": "event", "event": event, "params": params,
                 "attachments": [m for m, _ in attachments]},
                [b for _, b in attachments],
            )
        except Closed:
            self.closed.set()

    def call(self, method: str, params: Any, timeout: float = 120.0) -> Tuple[Any, Dict[str, bytes], Dict[str, dict]]:
        """Asks the host; waits for the answer. Returns the result, the
        attachments by name and their metadata by name. Must not be called
        on the reader thread."""
        q: "queue.Queue[Tuple[dict, List[bytes]]]" = queue.Queue()
        with self._pending_lock:
            rid = self._next
            self._next += 1
            self._pending[rid] = q
        self.write_frame({"type": "request", "id": rid, "method": method, "params": params})
        try:
            header, blobs = q.get(timeout=timeout)
        except queue.Empty:
            raise RpcError("%s did not respond to %s" % (APP, method), id=NO_ANSWER)
        if header.get("type") == "error":
            error = header.get("error", {})
            raise RpcError(error.get("message", "error"), id=(error.get("text") or {}).get("id"))
        metas = header.get("attachments") or []
        return (
            header.get("result"),
            {m["name"]: b for m, b in zip(metas, blobs)},
            {m["name"]: m for m in metas},
        )

    # -- serving ----------------------------------------------------------

    def serve(self, handle: Callable[[str, dict], Any], name: str = "The extension") -> None:
        """Handles the host's requests in order until the pipe closes.
        ``handle(method, params)`` returns the result (a dict) or raises
        RpcError for a plain-words refusal. Anything else it raises is a
        bug: answered "<name> could not do that", what Python said in
        ``data.raw``."""
        while True:
            item = self.requests.get()
            if item is None:
                return
            header, _ = item
            rid = header.get("id")
            method = header.get("method", "")
            try:
                result = handle(method, header.get("params") or {})
                self.respond(rid, result if result is not None else {})
            except RpcError as e:
                self.respond_error(rid, str(e), e.code)
            except Closed:
                return
            except Exception as e:  # a bug here must not kill the extension
                import traceback

                traceback.print_exc()
                try:
                    self.respond_error(rid, unforeseen(name), -32603, raw=python_words(e))
                except Closed:
                    return
