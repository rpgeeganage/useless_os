import pathlib
import sys
import unittest


ROOT = pathlib.Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "integrations" / "openclaw"))

from mcp_server import A2CClient, McpBridge  # noqa: E402


class FakeA2C(A2CClient):
    def __init__(self):
        super().__init__("http://test.invalid", "test-token")
        self.requests = []

    def _request(self, path, payload=None):
        self.requests.append((path, payload))
        if path == "/a2c/tools":
            return {
                "protocol_version": "0.2.0",
                "tools": [
                    {
                        "name": "file.read",
                        "capability": "storage.files",
                        "description": "Read a workspace file.",
                        "args_schema": {
                            "type": "object",
                            "properties": {"target": {"type": "string"}},
                            "required": ["target"],
                        },
                    },
                    {
                        "name": "health.read",
                        "capability": "system.health",
                        "description": "Read system health.",
                        "args_schema": {"type": "object", "properties": {}},
                    },
                ],
            }
        if payload["type"] == "HANDSHAKE":
            return {"type": "HANDSHAKE_ACK", "seq": payload["seq"], "session_id": payload["session_id"]}
        return {
            "type": "TOOL_RESULT",
            "seq": payload["seq"] + 1,
            "session_id": payload["session_id"],
            "tool_call_id": payload["tool_call_id"],
            "status": "success",
            "output": {"action": payload["tool"], "args": payload["args"]},
        }


class OpenClawMcpTests(unittest.TestCase):
    def setUp(self):
        self.client = FakeA2C()
        self.bridge = McpBridge(self.client)

    def test_discovery_maps_only_advertised_actions(self):
        initialize = self.bridge.reply({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})
        listing = self.bridge.reply({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
        self.assertEqual(initialize["result"]["serverInfo"]["name"], "useless-os-a2c")
        names = {item["name"] for item in listing["result"]["tools"]}
        self.assertEqual(names, {"useless_os__file_read", "useless_os__health_read"})
        self.assertTrue(all("shell" not in name for name in names))

    def test_tool_call_uses_a2c_handshake_and_action(self):
        reply = self.bridge.reply(
            {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": "useless_os__file_read", "arguments": {"target": "run-27.log"}},
            }
        )
        self.assertEqual(reply["result"]["structuredContent"]["output"]["action"], "file.read")
        self.assertEqual(self.client.requests[-2][1]["type"], "HANDSHAKE")
        self.assertEqual(self.client.requests[-1][1]["type"], "ACTION")
        self.assertEqual(self.client.requests[-1][1]["tool"], "file.read")

    def test_unknown_tool_is_an_mcp_protocol_error(self):
        reply = self.bridge.reply(
            {
                "jsonrpc": "2.0",
                "id": 1,
                "method": "tools/call",
                "params": {"name": "useless_os__shell", "arguments": {}},
            }
        )
        self.assertEqual(reply["error"]["code"], -32602)


if __name__ == "__main__":
    unittest.main()
