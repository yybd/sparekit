"""An MCP client that can't ask its user anything: it offers no elicitation, so the server
has to ask through the system's own dialog. Calls one tool and prints what it answered.

    mcp.py remove <id>...
"""
import json
import subprocess
import sys

server = subprocess.Popen(["sparekit-mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)


def send(message):
    server.stdin.write(json.dumps(message) + "\n")
    server.stdin.flush()


def answer(to):
    for line in server.stdout:
        message = json.loads(line)
        if message.get("id") == to and "method" not in message:
            return message
    sys.exit("the server ended without answering")


send({"jsonrpc": "2.0", "id": 1, "method": "initialize",
      "params": {"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "check", "version": "0"}}})
answer(1)
send({"jsonrpc": "2.0", "method": "notifications/initialized"})
send({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": sys.argv[1], "arguments": {"ids": sys.argv[2:]}}})
result = answer(2).get("result", {})
print("\n".join(part.get("text", "") for part in result.get("content", [])))
server.stdin.close()
