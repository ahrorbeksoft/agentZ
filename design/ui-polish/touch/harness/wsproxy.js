// TCP proxy for the WebSocket upgrade: rewrites the Origin header to
// https://agent.1lc.uz, since the server lets only that origin in and the test
// page is served at http://localhost:8102. Harness-only shim, no repo code.
// usage: node wsproxy.js <listenPort> <targetPort>
const net = require("net");
const [listenPort, targetPort] = [Number(process.argv[2]), Number(process.argv[3])];
net.createServer((client) => {
  let chunks = [];
  let headersDone = false;
  const onData = (data) => {
    chunks.push(data);
    const joined = Buffer.concat(chunks);
    if (joined.indexOf("\r\n\r\n") === -1) return;
    client.removeListener("data", onData);
    let text = joined.toString("latin1");
    if (/^Origin:/im.test(text)) {
      text = text.replace(/^Origin:.*$/im, "Origin: https://agent.1lc.uz");
    } else {
      text = text.replace(/\r\n/, "\r\nOrigin: https://agent.1lc.uz\r\n");
    }
    const upstream = net.connect(targetPort, "127.0.0.1", () => {
      upstream.write(Buffer.from(text, "latin1"));
      client.pipe(upstream);
      upstream.pipe(client);
    });
    upstream.on("error", () => client.destroy());
    client.on("error", () => upstream.destroy());
  };
  client.on("data", onData);
}).listen(listenPort, "127.0.0.1", () => console.log(`proxy ${listenPort} -> ${targetPort}`));
