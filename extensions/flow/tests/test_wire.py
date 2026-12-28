"""What Flow answers when a request fails with a bug:
a sentence in its own name, "Flow was unable to do that", and what Python
said behind the status bar's Details (``data.raw``), never "The extension
failed: 'NoneType' object has no attribute 'get'" as the message."""

from __future__ import annotations

import os
import threading
import unittest
from unittest import mock

import helpers  # noqa: F401

import wire


class UnforeseenTests(unittest.TestCase):
    def ask(self, handle):
        """One request served by ``handle`` as Flow serves them; the error
        envelope it answers, as the host reads it."""
        to_flow_r, to_flow_w = os.pipe()
        to_host_r, to_host_w = os.pipe()
        flow = wire.Peer(to_flow_r, to_host_w)
        host = wire.Peer(to_host_r, to_flow_w)
        flow.start_reader()
        serving = threading.Thread(target=flow.serve, args=(handle,), kwargs={"name": "Flow"}, daemon=True)
        serving.start()
        try:
            with mock.patch("traceback.print_exc"):
                host.write_frame({"type": "request", "id": 1, "method": "mode.action", "params": {}})
                header, _ = host.read_frame()
        finally:
            for fd in (to_flow_w, to_host_w):
                os.close(fd)
            serving.join(timeout=5)
            for fd in (to_flow_r, to_host_r):
                os.close(fd)
        return header

    def test_a_bug_is_said_in_flows_name_python_behind_details(self):
        def handle(method, params):
            return params.get("view").get("node")  # None has no `get`: a bug

        header = self.ask(handle)
        self.assertEqual(header["type"], "error")
        self.assertEqual(header["error"]["code"], -32603)
        self.assertEqual(header["error"]["message"], "Flow was unable to do that")
        self.assertEqual(header["error"]["data"], {"raw": "AttributeError: 'NoneType' object has no attribute 'get'"})

    def test_a_refusal_keeps_its_own_words(self):
        def handle(method, params):
            raise wire.RpcError("Stop the run to change its settings")

        header = self.ask(handle)
        self.assertEqual(header["error"], {"code": -32602, "message": "Stop the run to change its settings"})


if __name__ == "__main__":
    unittest.main()
