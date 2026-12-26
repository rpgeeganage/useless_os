#!/usr/bin/env python3
"""Expose an authenticated Useless OS A2C device as an MCP tool server.

The process speaks MCP over stdin/stdout so OpenClaw can launch it as a local
MCP server. All device work is still performed by Useless OS through A2C. The
bridge never executes a shell command and never turns a denied action into a
different action.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
import time
import urllib.error
import urllib.request
import uuid
from dataclasses import dataclass
from typing import Any


SERVER_NAME = "useless-os-a2c"
SERVER_VERSION = "0.1.0"
MCP_PROTOCOL_VERSION = "2024-11-05"


class BridgeError(RuntimeError):
    """An error that can safely be returned to an MCP caller."""


def read_token() -> str:
    token = os.environ.get("USELESS_OS_TOKEN", "").strip()
    token_file = os.environ.get("USELESS_OS_TOKEN_FILE", "").strip()
    if token_file:
        try:
            token = open(token_file, encoding="utf-8").read().strip()
        except OSError as exc:
            raise BridgeError("USELESS_OS_TOKEN_FILE could not be read") from exc
    if not token:
        raise BridgeError("set USELESS_OS_TOKEN_FILE or USELESS_OS_TOKEN")
    return token


def json_text(value: Any) -> str:
    if isinstance(value, str):
        return value
    return json.dumps(value, ensure_ascii=False, sort_keys=True)


def safe_tool_name(action: str) -> str:
    suffix = re.sub(r"[^A-Za-z0-9_-]", "_", action).strip("_")
    return f"useless_os__{suffix or 'action'}"


@dataclass
class AdvertisedTool:
    action: str
    name: str
    description: str
    schema: dict[str, Any]


class A2CClient:
    def __init__(self, base_url: str, token: str, timeout: float = 30.0) -> None:
        self.base_url = base_url.rstrip("/")
        self.token = token
        self.timeout = timeout
        self.session_id = f"openclaw-{uuid.uuid4().hex}"
        self.sequence = 0
        self._catalog: tuple[float, dict[str, AdvertisedTool]] | None = None

    def _request(self, path: str, payload: dict[str, Any] | None = None) -> dict[str, Any]:
        url = f"{self.base_url}{path}"
        headers = {"Authorization": f"Bearer {self.token}"}
        data = None
        if payload is not None:
            headers["Content-Type"] = "application/json"
            data = json.dumps(payload).encode("utf-8")
        request = urllib.request.Request(url, data=data, headers=headers, method="POST" if data else "GET")
        try:
            action = (payload or {}).get("tool", "")
            timeout = max(self.timeout, 360.0) if action.startswith(("sandbox.", "factory.")) else self.timeout
            with urllib.request.urlopen(request, timeout=timeout) as response:
                body = response.read()
        except urllib.error.HTTPError as exc:
            if exc.code == 401:
                raise BridgeError("Useless OS rejected the A2C credential") from exc
            if exc.code == 403:
                raise BridgeError("Useless OS denied the A2C request") from exc
            raise BridgeError(f"Useless OS A2C returned HTTP {exc.code}") from exc
        except (urllib.error.URLError, TimeoutError) as exc:
            raise BridgeError("could not reach the Useless OS A2C endpoint") from exc
        try:
            value = json.loads(body.decode("utf-8"))
        except (UnicodeDecodeError, json.JSONDecodeError) as exc:
            raise BridgeError("Useless OS returned invalid JSON") from exc
        if not isinstance(value, dict):
            raise BridgeError("Useless OS returned a non-object response")
        return value

    def catalog(self, refresh: bool = False) -> dict[str, AdvertisedTool]:
        now = time.monotonic()
        if not refresh and self._catalog and now - self._catalog[0] < 5:
            return self._catalog[1]
        response = self._request("/a2c/tools")
        raw_tools = response.get("tools")
        if not isinstance(raw_tools, list):
            raise BridgeError("Useless OS returned no A2C tool catalog")
        catalog: dict[str, AdvertisedTool] = {}
        used_names: set[str] = set()
        for raw in raw_tools:
            if not isinstance(raw, dict) or not isinstance(raw.get("name"), str):
                continue
            action = raw["name"]
            name = safe_tool_name(action)
            if name in used_names:
                raise BridgeError(f"conflicting MCP tool name for action {action}")
            used_names.add(name)
            schema = raw.get("args_schema")
            if not isinstance(schema, dict):
                schema = {"type": "object", "properties": {}}
            description = str(raw.get("description") or f"Typed Useless OS action {action}")
            capability = raw.get("capability")
            if capability:
                description = f"[{capability}] {description}"
            description += f" Canonical action: {action}. No shell access."
            catalog[name] = AdvertisedTool(action, name, description, schema)
        self._catalog = (now, catalog)
        return catalog

    def _handshake(self) -> None:
        response = self._request(
            "/a2c",
            {"type": "HANDSHAKE", "seq": 1, "session_id": self.session_id},
        )
        if response.get("type") != "HANDSHAKE_ACK":
            raise BridgeError("Useless OS did not acknowledge the A2C handshake")
        self.sequence = max(self.sequence, int(response.get("seq", 1)))

    def call(self, tool: AdvertisedTool, arguments: dict[str, Any]) -> dict[str, Any]:
        if not isinstance(arguments, dict):
            raise BridgeError("MCP tool arguments must be an object")
        self._handshake()
        self.sequence += 1
        response = self._request(
            "/a2c",
            {
                "type": "ACTION",
                "seq": self.sequence,
                "session_id": self.session_id,
                "tool_call_id": uuid.uuid4().hex,
                "tool": tool.action,
                "args": arguments,
            },
        )
        return response


class McpBridge:
    def __init__(self, client: A2CClient) -> None:
        self.client = client

    def reply(self, request: dict[str, Any]) -> dict[str, Any] | None:
        method = request.get("method")
        request_id = request.get("id")
        if request_id is None and isinstance(method, str) and method.startswith("notifications/"):
            return None
        if not isinstance(method, str):
            return self.error(request_id, -32600, "invalid MCP request")
        try:
            if method == "initialize":
                return self.result(
                    request_id,
                    {
                        "protocolVersion": MCP_PROTOCOL_VERSION,
                        "capabilities": {"tools": {"listChanged": False}},
                        "serverInfo": {"name": SERVER_NAME, "version": SERVER_VERSION},
                        "instructions": "Use only the advertised typed Useless OS tools. There is no shell tool.",
                    },
                )
            if method == "ping":
                return self.result(request_id, {})
            if method == "tools/list":
                tools = self.client.catalog()
                return self.result(
                    request_id,
                    {
                        "tools": [
                            {
                                "name": item.name,
                                "description": item.description,
                                "inputSchema": item.schema,
                            }
                            for item in tools.values()
                        ]
                    },
                )
            if method == "tools/call":
                params = request.get("params")
                if not isinstance(params, dict) or not isinstance(params.get("name"), str):
                    return self.error(request_id, -32602, "tools/call requires a tool name")
                tools = self.client.catalog()
                tool = tools.get(params["name"])
                if tool is None:
                    tools = self.client.catalog(refresh=True)
                    tool = tools.get(params["name"])
                if tool is None:
                    return self.error(request_id, -32602, "unknown Useless OS tool")
                response = self.client.call(tool, params.get("arguments", {}))
                status = response.get("status")
                if status == "success":
                    output = response.get("output", "")
                    return self.result(
                        request_id,
                        {
                            "content": [{"type": "text", "text": json_text(output)}],
                            "structuredContent": {"status": "success", "output": output},
                        },
                    )
                error = response.get("error") or {"code": "A2C_ERROR", "message": "Useless OS rejected the action"}
                return self.result(
                    request_id,
                    {
                        "content": [{"type": "text", "text": json_text(error)}],
                        "isError": True,
                        "structuredContent": {"status": "error", "error": error},
                    },
                )
            return self.error(request_id, -32601, f"unsupported MCP method: {method}")
        except BridgeError as exc:
            return self.result(
                request_id,
                {
                    "content": [{"type": "text", "text": str(exc)}],
                    "isError": True,
                },
            )

    @staticmethod
    def result(request_id: Any, value: dict[str, Any]) -> dict[str, Any]:
        return {"jsonrpc": "2.0", "id": request_id, "result": value}

    @staticmethod
    def error(request_id: Any, code: int, message: str) -> dict[str, Any]:
        return {"jsonrpc": "2.0", "id": request_id, "error": {"code": code, "message": message}}


def run_stdio(bridge: McpBridge) -> int:
    for line in sys.stdin:
        if not line.strip():
            continue
        try:
            request = json.loads(line)
        except json.JSONDecodeError:
            response = bridge.error(None, -32700, "invalid JSON")
        else:
            if not isinstance(request, dict):
                response = bridge.error(None, -32600, "invalid MCP request")
            else:
                response = bridge.reply(request)
        if response is not None:
            sys.stdout.write(json.dumps(response, ensure_ascii=False, separators=(",", ":")) + "\n")
            sys.stdout.flush()
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="fetch the Useless OS catalog and print a safe summary")
    args = parser.parse_args()
    try:
        client = A2CClient(os.environ.get("USELESS_OS_URL", "http://127.0.0.1:8787"), read_token())
        if args.check:
            catalog = client.catalog(refresh=True)
            print(json.dumps({"server": SERVER_NAME, "tools": sorted(item.action for item in catalog.values())}))
            return 0
        return run_stdio(McpBridge(client))
    except BridgeError as exc:
        print(f"openclaw-mcp: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
