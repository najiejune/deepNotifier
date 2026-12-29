# Python 3.10+; dependency: aiohttp
# Run: python -m pip install aiohttp && python server.py
import uuid
from datetime import datetime, timedelta, timezone

from aiohttp import WSMsgType, web

clients: dict[web.WebSocketResponse, str] = {}
devices: dict[str, tuple[str, datetime]] = {}


def now() -> str:
    return datetime.now(timezone.utc).isoformat()


def ws_token_expiry() -> datetime:
    return datetime.now(timezone.utc) + timedelta(hours=1)


def hello() -> dict:
    return {"v": 1, "type": "hello", "server_time": now(), "missed_events": 0}


async def error(socket: web.WebSocketResponse, request_id: str | None, code: str, message: str) -> None:
    await socket.send_json({
        "v": 1, "type": "error", "request_id": request_id,
        "code": code, "message": message, "retryable": False,
    })


async def websocket(request: web.Request) -> web.WebSocketResponse:
    socket = web.WebSocketResponse()
    await socket.prepare(request)
    authenticated = False
    registered = False
    token = request.query.get("token")
    if token:
        device = devices.get(token)
        if not device or device[1] <= datetime.now(timezone.utc):
            await error(socket, None, "unauthorized", "invalid ws_token")
            await socket.close()
            return socket
        clients[socket] = device[0]
        registered = True
        await socket.send_json(hello())
    else:
        await socket.send_json({"v": 1, "type": "auth_required", "method": "basic"})

    try:
        async for incoming in socket:
            if incoming.type != WSMsgType.TEXT:
                continue
            try:
                message = incoming.json()
            except ValueError:
                await error(socket, None, "invalid_request", "invalid JSON")
                continue
            kind = message.get("type")
            request_id = message.get("request_id")
            if kind == "authenticate":
                valid = (message.get("method") == "basic" and message.get("username") and message.get("password"))
                if not valid:
                    await error(socket, request_id, "unauthorized", "invalid credentials")
                    continue
                authenticated = True
                await socket.send_json({"v": 1, "type": "authenticated", "request_id": request_id})
            elif kind == "register_device":
                if not authenticated:
                    await error(socket, request_id, "unauthorized", "authenticate first")
                    continue
                device_id = f"dev_{uuid.uuid4()}"
                ws_token = f"wst_{uuid.uuid4()}"
                expires_at = ws_token_expiry()
                devices[ws_token] = (device_id, expires_at)
                clients[socket] = device_id
                registered = True
                await socket.send_json({
                    "v": 1, "type": "device_registered", "request_id": request_id,
                    "device_id": device_id, "ws_token": ws_token, "ws_token_expires_at": expires_at.isoformat(),
                    "user": {"username": "demo-user", "display_name": "Demo User"},
                })
                await socket.send_json(hello())
            elif kind == "catch_up":
                if not registered:
                    await error(socket, request_id, "forbidden", "register first")
                    continue
                await socket.send_json({"v": 1, "type": "events", "request_id": request_id, "events": []})
            elif kind in {"update_push_token", "unregister_device"}:
                if not registered:
                    await error(socket, request_id, "forbidden", "register first")
                    continue
                if kind == "unregister_device":
                    clients.pop(socket, None)
                    registered = False
                await socket.send_json({"v": 1, "type": "operation_succeeded", "request_id": request_id})
            elif kind == "notification_feedback":
                print("feedback:", message.get("event_id"), message.get("action"))
    finally:
        clients.pop(socket, None)
    return socket


async def push(request: web.Request) -> web.Response:
    body = await request.json()
    severity = str(body.get("severity", "Info")).capitalize()
    if severity not in {"Info", "Warning", "Critical"}:
        severity = "Info"
    event = {
        "id": str(uuid.uuid4()), "source": "Custom",
        "event_type": body.get("event_type") or "demo",
        "title": body.get("title", ""), "body": body.get("body", ""),
        "severity": severity, "timestamp": now(), "url": body.get("url"),
        "raw_payload": None,
    }
    delivered = 0
    for socket, device_id in list(clients.items()):
        if not device_id or socket.closed:
            clients.pop(socket, None)
            continue
        await socket.send_json({"v": 1, "type": "notification", "event": event})
        delivered += 1
    return web.json_response({"delivered_to": delivered})


app = web.Application()
app.router.add_get("/api/v1/ws", websocket)
app.router.add_get("/healthz", lambda _: web.Response(text="ok"))
app.router.add_post("/push", push)

if __name__ == "__main__":
    print("WSS protocol demo on :3930; add TLS in front; authentication: basic")
    web.run_app(app, host="0.0.0.0", port=3930)
