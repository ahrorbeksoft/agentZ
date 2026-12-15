#!/usr/bin/env python3
"""A small client for a scratch agentz-server's local socket, for the capture rig.

Speaks the length-prefixed JSON protocol of `agentz_protocol/src/framing.rs` to
`server.sock` in the server's data directory, so the capture rig can add a project,
create threads and send prompts without driving the canvas UI for it.

    azctl.py <data-dir> add-project /tmp/az-proj-104
    azctl.py <data-dir> create-thread <project-id> mock
    azctl.py <data-dir> prompt <thread-id> "hello"
    azctl.py <data-dir> threads          # lists the session snapshot's threads
    azctl.py <data-dir> raw '<request json>'

Prints the answer's JSON.
"""

import json
import socket
import struct
import sys

PROTOCOL_VERSION = None  # read lazily; a wrong version only gets a refused handshake


def read_message(sock):
    length_bytes = b""
    while len(length_bytes) < 4:
        chunk = sock.recv(4 - len(length_bytes))
        if not chunk:
            return None
        length_bytes += chunk
    (length,) = struct.unpack("<I", length_bytes)
    body = b""
    while len(body) < length:
        chunk = sock.recv(min(1 << 20, length - len(body)))
        if not chunk:
            raise RuntimeError("the socket closed mid-message")
        body += chunk
    return json.loads(body)


def write_message(sock, message):
    body = json.dumps(message).encode()
    sock.sendall(struct.pack("<I", len(body)) + body)


class Client:
    def __init__(self, data_dir):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.connect(f"{data_dir}/server.sock")
        self.next_id = 1
        write_message(self.sock, {
            "protocol_version": self.protocol_version(data_dir),
            "client_version": "rig",
            "client_kind": "Cli",
            "bare": False,
            "machine": None,
        })
        welcome = read_message(self.sock)
        if welcome.get("error"):
            raise RuntimeError(f"the server refused us: {welcome['error']}")

    @staticmethod
    def protocol_version(data_dir):
        # The server refuses a wrong version with its own in the welcome's error,
        # so try 1 first and reread. Cheaper: most rigs build server and client
        # from the same commit, and the version is in the protocol crate. Read it
        # from the checkout when it's beside the data dir; fall back to guessing.
        import re
        for base in ("/home/ubuntu/work/agentz-55d97ad1",):
            try:
                text = open(f"{base}/crates/agentz_protocol/src/agentz_protocol.rs").read()
                match = re.search(r"PROTOCOL_VERSION: u32 = (\d+)", text)
                if match:
                    return int(match.group(1))
            except OSError:
                pass
        return 1

    def call(self, request, wait_events=0.0):
        request_id = self.next_id
        self.next_id += 1
        write_message(self.sock, {"Request": {"id": request_id, "request": request}})
        events = []
        while True:
            message = read_message(self.sock)
            if message is None:
                raise RuntimeError("the server closed the connection")
            if "Response" in message and message["Response"]["id"] == request_id:
                result = message["Response"]["result"]
                if "Err" in result:
                    raise RuntimeError(result["Err"]["message"])
                return result.get("Ok"), events
            events.append(message)


def main():
    data_dir, command, args = sys.argv[1], sys.argv[2], sys.argv[3:]
    client = Client(data_dir)

    def show(result):
        print(json.dumps(result))

    if command == "add-project":
        result, _ = client.call({"AddProject": {"path": args[0]}})
        show(result)
    elif command == "create-thread":
        project_id = int(args[0])
        agent = args[1] if len(args) > 1 else "mock"
        result, _ = client.call({"CreateThread": {
            "project_id": project_id,
            "agent_id": agent,
            "workspace": "Checkout",
            "account": "Default",
            "config_options": [],
        }})
        show(result)
    elif command == "new-thread":
        # Creates a thread and sends its first prompt in one session: an empty draft is
        # removed once nothing watches it, so creating and prompting can't be two runs.
        project_id = int(args[0])
        text = " ".join(args[1:])
        result, _ = client.call({"CreateThread": {
            "project_id": project_id,
            "agent_id": "mock",
            "workspace": "Checkout",
            "account": "Default",
            "config_options": [],
        }})
        thread = result["ThreadCreated"]
        connection = {"Thread": thread}
        client.call({"SubscribeThread": connection})
        client.call({"Prompt": {
            "connection": connection,
            "prompt": [{"text": text}],
        }})
        show(thread)
    elif command == "prompt":
        thread = int(args[0])
        text = " ".join(args[1:])
        connection = {"Thread": thread}
        client.call({"SubscribeThread": connection})
        result, _ = client.call({"Prompt": {
            "connection": connection,
            "prompt": [{"text": text}],
        }})
        show(result)
    elif command == "cancel":
        result, _ = client.call({"Cancel": {"Thread": int(args[0])}})
        show(result)
    elif command == "threads":
        result, _ = client.call("SubscribeSession")
        session = result[0] if isinstance(result, list) else result
        show(session)
    elif command == "raw":
        result, _ = client.call(json.loads(args[0]))
        show(result)
    else:
        sys.exit(f"unknown command {command}")


if __name__ == "__main__":
    main()
