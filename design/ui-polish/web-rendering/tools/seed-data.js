// Seeds the scratch server with the demo data the harness shoots: one project (~/azwr/project)
// with a thread that ran the mock's `demo` prompt and one that ran `hello`. Speaks the
// server protocol (length-prefixed JSON, crates/agentz_protocol/src/framing.rs) over the
// data directory's unix socket. Usage:
//
//   node seed-data.js <socket> <project-dir> <out-json>
//
// Idempotent: a thread whose first message is the prompt already counts as seeded.
// Writes {"demoThreadId": n, "helloThreadId": n, "demoTitle": "…"} to <out-json>.

const net = require("net");
const fs = require("fs");

const [socketPath, projectDir, outJson] = process.argv.slice(2);

function frame(message) {
  const body = Buffer.from(JSON.stringify(message), "utf8");
  const head = Buffer.alloc(4);
  head.writeUInt32LE(body.length, 0);
  return Buffer.concat([head, body]);
}

class Client {
  constructor(socket) {
    this.socket = socket;
    this.buffer = Buffer.alloc(0);
    this.nextId = 1;
    this.pending = new Map();
    this.events = [];
    socket.on("data", (data) => {
      this.buffer = Buffer.concat([this.buffer, data]);
      for (;;) {
        if (this.buffer.length < 4) break;
        const length = this.buffer.readUInt32LE(0);
        if (this.buffer.length < 4 + length) break;
        const body = this.buffer.subarray(4, 4 + length);
        this.buffer = this.buffer.subarray(4 + length);
        const message = JSON.parse(body.toString("utf8"));
        if (message.Response !== undefined) {
          const { id, result } = message.Response;
          const pending = this.pending.get(id);
          if (pending) {
            this.pending.delete(id);
            if (result && "Ok" in result) pending.resolve(result.Ok);
            else if (result && "Err" in result) pending.reject(new Error(JSON.stringify(result.Err)));
            else pending.resolve(result);
          }
        } else if (message.Event !== undefined) {
          this.events.push(message.Event);
        } else if (message.id !== undefined) {
          // ServerMessage is externally tagged: {Response: …} or {Event: …}; but be lenient.
          this.events.push(message);
        }
      }
    });
  }

  send(request) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.socket.write(frame({ Request: { id, request } }));
    });
  }
}

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function connect() {
  const socket = net.connect(socketPath);
  await new Promise((resolve, reject) => {
    socket.once("connect", resolve);
    socket.once("error", reject);
  });
  const client = new Client(socket);
  // The handshake: ClientHello, then the server's welcome frame, which here is read as a
  // bare message before any response.
  socket.write(
    frame({
      protocol_version: 3,
      client_version: "0.0.0-harness",
      client_kind: "App",
      bare: false,
      machine: null,
    })
  );
  await sleep(500);
  return client;
}

// Responses of one variant come back as {<Variant>: value}; the framing here resolves them
// into the raw result object.
function variant(result, name) {
  if (result && typeof result === "object" && name in result) return result[name];
  return undefined;
}

async function main() {
  const client = await connect();

  // The session snapshot lists the projects and their threads.
  const session = variant(await client.send("SubscribeSession"), "Session");
  if (!session) throw new Error("no session snapshot");

  const projects = session.projects ?? session;
  const projectList = projects.projects ?? [];
  let project = projectList.find((p) => p.path === projectDir);
  if (!project) {
    const added = await client.send({ AddProject: { path: projectDir } });
    const projectId = variant(added, "ProjectAdded");
    if (projectId === undefined) throw new Error(`AddProject: ${JSON.stringify(added)}`);
    project = { id: projectId };
    console.log(`project added: ${projectId}`);
  } else {
    console.log(`project already there: ${JSON.stringify(project.id)}`);
  }
  const projectId = typeof project.id === "object" ? project.id : project.id;

  // Existing threads of the project, by their first message if the snapshot says.
  const threads = project.threads ?? projectList.find((p) => p.id === projectId)?.threads ?? [];

  async function ensureThread(prompt) {
    const existing = threads.find(
      (t) => (t.title ?? "").toLowerCase().includes(prompt) || (t.first_message ?? "").includes(prompt)
    );
    if (existing) {
      console.log(`thread for "${prompt}" already there: ${existing.id}`);
      return typeof existing.id === "number" ? existing.id : existing.id;
    }
    const created = await client.send({
      CreateThread: {
        project_id: projectId,
        agent_id: "mock",
        workspace: "Checkout",
        account: "Default",
        config_options: [],
      },
    });
    const threadId = variant(created, "ThreadCreated");
    if (threadId === undefined) throw new Error(`CreateThread: ${JSON.stringify(created)}`);
    console.log(`thread created: ${threadId}, sending "${prompt}"`);
    const connection = { Thread: threadId };
    await client.send({ SubscribeThread: connection });
    await client.send({
      Prompt: { connection, prompt: [{ text: prompt }] },
    });
    // The mock's turns end in seconds; give them a generous wait.
    await sleep(prompt === "demo" ? 12000 : 6000);
    return threadId;
  }

  const demoThreadId = await ensureThread("demo");
  const helloThreadId = await ensureThread("hello");

  fs.writeFileSync(
    outJson,
    JSON.stringify({ demoThreadId, helloThreadId, projectId }, null, 2)
  );
  console.log(`seeded: ${outJson}`);
  client.socket.end();
  process.exit(0);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
