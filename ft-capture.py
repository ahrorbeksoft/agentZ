import base64, json, os, socket, struct, subprocess, sys, tempfile, time
root = os.getcwd()
version = int(sys.argv[1])
base = tempfile.mkdtemp(prefix="azft.", dir="/tmp")
data, project = base + "/data", base + "/shop"
os.makedirs(data + "/agents"); os.makedirs(project)
subprocess.run("git init -q && git -c user.email=a@example.com -c user.name=a commit -q --allow-empty -m init", shell=True, cwd=project, check=True)
json.dump({"mock": {"name": "Mock", "command": {"path": "/usr/bin/python3", "args": [root + "/crates/agent_thread/test_support/mock_agent.py"], "env": {"MOCK_CRASH_FILE": base + "/crashed"}}, "accounts": {"home_variables": {"MOCK_HOME": ""}, "login_variables": ["MOCK_API_KEY"]}}}, open(data + "/agents/custom.json", "w"))
json.dump({"mock": {"accounts": [{"id": 1}], "last_id": 1}}, open(data + "/agents/accounts.json", "w"))
json.dump({"theme_mode": "dark"}, open(data + "/settings.json", "w"))
env = {k: v for k, v in os.environ.items() if not k.startswith(("CLAUDE", "AGENTZ_"))}
env.update(AGENTZ_DATA_DIR=data, AGENTZ_TAILSCALE="")
server = root + "/target/debug/agentz-server"
subprocess.run([server, "start"], env=env, check=True, stdout=subprocess.DEVNULL)
s = socket.socket(socket.AF_UNIX); s.connect(data + "/server.sock")
def send(m):
    b = json.dumps(m).encode(); s.sendall(struct.pack("<I", len(b)) + b)
def read(n):
    b = b""
    while len(b) < n:
        c = s.recv(n - len(b))
        if not c: raise SystemExit("closed")
        b += c
    return b
def recv(): return json.loads(read(struct.unpack("<I", read(4))[0]))
send({"protocol_version": version, "client_version": "0.0.0-harness", "client_kind": "App", "bare": False, "machine": None})
last = [0]
def ask(r):
    last[0] += 1; send({"Request": {"id": last[0], "request": r}})
    while True:
        m = recv()
        if m.get("Response", {}).get("id") == last[0]:
            r = m["Response"]["result"]
            if "Err" in r: print("ERR", r, file=sys.stderr)
            return r.get("Ok")
ask("SubscribeSession")
pid = ask({"AddProject": {"path": project}})["ProjectAdded"]
def thread(prompt, wait=2.5):
    t = ask({"CreateThread": {"project_id": pid, "agent_id": "mock", "workspace": "Checkout", "account": "Default", "config_options": []}})["ThreadCreated"]
    c = {"Thread": t}; ask({"SubscribeThread": c})
    time.sleep(1.5); ask({"Prompt": {"connection": c, "prompt": [{"text": prompt}]}}); time.sleep(wait)
    return c
thread("hello"); thread("crash"); c = thread("network-error")
display = ":117"
def shots(size, mode, names):
    json.dump({"theme_mode": mode}, open(data + "/settings.json", "w"))
    x = subprocess.Popen(["Xvfb", display, "-screen", "0", size + "x24"], stderr=subprocess.DEVNULL); time.sleep(1)
    e = dict(env, DISPLAY=display)
    app = subprocess.Popen([root + "/target/debug/agentz"], env=e, stdout=open(base + "/app.log", "a"), stderr=subprocess.STDOUT)
    run = lambda *a: subprocess.run(["xdotool", *a], env=e, capture_output=True, text=True).stdout
    for _ in range(40):
        win = run("search", "--onlyvisible", "--name", ".").split()
        if win: break
        time.sleep(.5)
    w, h = size.split("x"); run("windowmove", win[0], "0", "0", "windowsize", win[0], w, h); time.sleep(4)
    for name in names:
        run("key", "ctrl+p"); time.sleep(.8); run("type", "--delay", "20", name); time.sleep(1); run("key", "Return"); time.sleep(2.5)
        out = f"{base}/{name}-{mode}-{size}.png"
        subprocess.run(["import", "-window", "root", out], env=e, check=True)
        print("PNG", os.path.basename(out), base64.b64encode(open(out, "rb").read()).decode())
    app.terminate(); app.wait(); x.terminate(); x.wait()
try:
    shots("1440x900", "dark", ["crash", "network-error"])
finally:
    subprocess.run([server, "stop"], env=env, stdout=subprocess.DEVNULL)
