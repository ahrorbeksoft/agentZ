"""Minimal agentz-server protocol client for test setup.
usage: python3 azclient.py <command> [args]
  add-project <path>
  create-thread <project_id>
  prompt <thread_id> <text>
  setup <project_path>   — all three, prints thread id
"""
import json, socket, struct, sys

SOCK = "/tmp/az-touch-102/data/server.sock"

def read_message(sock):
    hdr = b""
    while len(hdr) < 4:
        chunk = sock.recv(4 - len(hdr))
        if not chunk:
            return None
        hdr += chunk
    (length,) = struct.unpack("<I", hdr)
    body = b""
    while len(body) < length:
        chunk = sock.recv(length - len(body))
        if not chunk:
            raise IOError("truncated")
        body += chunk
    return json.loads(body)

def write_message(sock, obj):
    body = json.dumps(obj).encode()
    sock.sendall(struct.pack("<I", len(body)) + body)

class Client:
    def __init__(self):
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.connect(SOCK)
        self.next_id = 1
        write_message(self.sock, {
            "protocol_version": 3,
            "client_version": "0.6.4",
            "client_kind": "Cli",
            "bare": False,
            "machine": None,
        })
        self.welcome = read_message(self.sock)

    def request(self, request, timeout=30):
        rid = self.next_id
        self.next_id += 1
        write_message(self.sock, {"Request": {"id": rid, "request": request}})
        self.sock.settimeout(timeout)
        while True:
            msg = read_message(self.sock)
            if msg is None:
                raise IOError("server closed")
            if "Response" in msg and msg["Response"].get("id") == rid:
                result = msg["Response"].get("result")
                if isinstance(result, dict) and "Ok" in result:
                    return result["Ok"]
                if isinstance(result, dict) and "Err" in result:
                    raise IOError("server error: " + str(result["Err"])[:300])
                return result

def main():
    cmd = sys.argv[1]
    c = Client()
    if cmd == "add-project":
        print(json.dumps(c.request({"AddProject": {"path": sys.argv[2]}})))
    elif cmd == "create-thread":
        print(json.dumps(c.request({"CreateThread": {
            "project_id": int(sys.argv[2]),
            "agent_id": "mock",
            "workspace": "Checkout",
            "account": "Default",
            "config_options": [],
        }}),))
    elif cmd == "prompt":
        print(json.dumps(c.request({"Prompt": {
            "connection": {"Thread": int(sys.argv[2])},
            "prompt": [{"text": sys.argv[3]}],
        }}, timeout=120)))
    elif cmd == "setup":
        r = c.request({"AddProject": {"path": sys.argv[2]}})
        print("add-project:", json.dumps(r), file=sys.stderr)
        pid = r["ProjectAdded"] if isinstance(r, dict) and "ProjectAdded" in r else r
        r = c.request({"CreateThread": {
            "project_id": pid if isinstance(pid, int) else int(pid),
            "agent_id": "mock",
            "workspace": "Checkout",
            "account": "Default",
            "config_options": [],
        }})
        print("create-thread:", json.dumps(r), file=sys.stderr)
        tid = r.get("ThreadCreated") if isinstance(r, dict) else r
        r = c.request({"Prompt": {
            "connection": {"Thread": tid if isinstance(tid, int) else int(tid)},
            "prompt": [{"text": "demo"}],
        }}, timeout=120)
        print("prompt:", json.dumps(r)[:200], file=sys.stderr)
        print(json.dumps({"project": pid, "thread": tid}))
    else:
        sys.exit("unknown command")

if __name__ == "__main__":
    main()
