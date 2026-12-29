// Node.js 18+; dependency: ws
// Standalone setup: npm init -y && npm pkg set type=module && npm install ws
// Run: node server.js
import http from "node:http";
import { randomUUID } from "node:crypto";
import { WebSocketServer, WebSocket } from "ws";

const clients = new Map();
const devices = new Map();
const now = () => new Date().toISOString();
const wsTokenExpiry = () => new Date(Date.now() + 3600_000).toISOString();

async function readJson(request) {
  let text = "";
  for await (const chunk of request) text += chunk;
  return JSON.parse(text);
}

function send(client, message) {
  if (client.readyState === WebSocket.OPEN) client.send(JSON.stringify(message));
}

function error(client, requestId, code, message) {
  send(client, { v: 1, type: "error", request_id: requestId || undefined, code, message, retryable: false });
}

function hello() {
  return { v: 1, type: "hello", server_time: now(), missed_events: 0 };
}

const server = http.createServer(async (request, response) => {
  if (request.method === "GET" && request.url === "/healthz") {
    response.writeHead(200).end("ok");
    return;
  }
  if (request.method === "POST" && request.url === "/push") {
    const input = await readJson(request);
    const event = {
      id: randomUUID(), source: "Custom", event_type: input.event_type || "demo",
      title: input.title || "", body: input.body || "",
      severity: ["Info", "Warning", "Critical"].includes(input.severity) ? input.severity : "Info",
      timestamp: now(), url: input.url || null, raw_payload: null,
    };
    let delivered = 0;
    for (const [client, deviceId] of clients) {
      if (deviceId && client.readyState === WebSocket.OPEN) {
        send(client, { v: 1, type: "notification", event });
        delivered += 1;
      }
    }
    response.writeHead(200, { "Content-Type": "application/json" });
    response.end(JSON.stringify({ delivered_to: delivered }));
    return;
  }
  response.writeHead(404).end();
});

const sockets = new WebSocketServer({ noServer: true });
server.on("upgrade", (request, socket, head) => {
  const url = new URL(request.url, "http://localhost");
  if (url.pathname !== "/api/v1/ws") return socket.destroy();
  sockets.handleUpgrade(request, socket, head, (client) => {
    const token = url.searchParams.get("token");
    let authenticated = false;
    let registered = false;
    if (token) {
      const device = devices.get(token);
      if (!device || Date.parse(device.expiresAt) <= Date.now()) {
        error(client, "", "unauthorized", "invalid ws_token");
        client.close();
        return;
      }
      clients.set(client, device.deviceId);
      registered = true;
      send(client, hello());
    } else {
      send(client, { v: 1, type: "auth_required", method: "basic" });
    }
    const heartbeat = setInterval(() => send(client, { v: 1, type: "ping", ts: Math.floor(Date.now() / 1000) }), 25000);
    client.on("message", (data) => {
      let message;
      try { message = JSON.parse(data.toString()); } catch { return error(client, "", "invalid_request", "invalid JSON"); }
      if (message.type === "authenticate") {
        const valid = message.method === "basic" && message.username && message.password;
        if (!valid) return error(client, message.request_id, "unauthorized", "invalid credentials");
        authenticated = true;
        return send(client, { v: 1, type: "authenticated", request_id: message.request_id });
      }
      if (message.type === "register_device") {
        if (!authenticated) return error(client, message.request_id, "unauthorized", "authenticate first");
        const deviceId = `dev_${randomUUID()}`;
        const wsToken = `wst_${randomUUID()}`;
        const expiresAt = wsTokenExpiry();
        devices.set(wsToken, { deviceId, expiresAt });
        clients.set(client, deviceId);
        registered = true;
        send(client, {
          v: 1, type: "device_registered", request_id: message.request_id,
          device_id: deviceId, ws_token: wsToken, ws_token_expires_at: expiresAt,
          user: { username: "demo-user", display_name: "Demo User" },
        });
        send(client, hello());
        return console.log(`registered ${deviceId} (${message.platform}, ${message.push_provider || "none"})`);
      }
      if (message.type === "catch_up") {
        if (!registered) return error(client, message.request_id, "forbidden", "register first");
        return send(client, { v: 1, type: "events", request_id: message.request_id, events: [] });
      }
      if (message.type === "update_push_token" || message.type === "unregister_device") {
        if (!registered) return error(client, message.request_id, "forbidden", "register first");
        if (message.type === "unregister_device") {
          clients.delete(client);
          registered = false;
        }
        return send(client, { v: 1, type: "operation_succeeded", request_id: message.request_id });
      }
      if (message.type === "notification_feedback") console.log("feedback:", message.event_id, message.action);
    });
    client.on("close", () => { clearInterval(heartbeat); clients.delete(client); });
    client.on("error", () => { clearInterval(heartbeat); clients.delete(client); });
  });
});

server.listen(3930, "0.0.0.0", () => {
  console.log("WSS protocol demo listening on :3930; add TLS in front; authentication: basic");
});
