// .NET 8+; no external packages.
using System.Collections.Concurrent;
using System.Net.WebSockets;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

var builder = WebApplication.CreateBuilder(args);
var app = builder.Build();
var clients = new ConcurrentDictionary<WebSocket, string>();
var devices = new ConcurrentDictionary<string, string>();
var deviceExpiries = new ConcurrentDictionary<string, DateTimeOffset>();

app.UseWebSockets();
app.MapGet("/healthz", () => "ok");
app.Map("/api/v1/ws", async context =>
{
    if (!context.WebSockets.IsWebSocketRequest)
    {
        context.Response.StatusCode = 400;
        return;
    }
    using var socket = await context.WebSockets.AcceptWebSocketAsync();
    var authenticated = false;
    var registered = false;
    var token = context.Request.Query["token"].ToString();
    if (!string.IsNullOrEmpty(token))
    {
        if (!devices.TryGetValue(token, out var existingDevice) ||
            !deviceExpiries.TryGetValue(token, out var expiry) || expiry <= DateTimeOffset.UtcNow)
        {
            await SendError(socket, null, "unauthorized", "invalid ws_token");
            await socket.CloseAsync(WebSocketCloseStatus.PolicyViolation, "unauthorized", CancellationToken.None);
            return;
        }
        clients[socket] = existingDevice;
        registered = true;
        await SendJson(socket, Hello());
    }
    else
    {
        await SendJson(socket, new { v = 1, type = "auth_required", method = "basic" });
    }

    var buffer = new byte[64 * 1024];
    while (socket.State == WebSocketState.Open)
    {
        var result = await socket.ReceiveAsync(new ArraySegment<byte>(buffer), CancellationToken.None);
        if (result.MessageType == WebSocketMessageType.Close) break;
        if (result.MessageType != WebSocketMessageType.Text) continue;
        JsonDocument document;
        try { document = JsonDocument.Parse(buffer.AsSpan(0, result.Count)); }
        catch (JsonException)
        {
            await SendError(socket, null, "invalid_request", "invalid JSON");
            continue;
        }
        using (document)
        {
            var root = document.RootElement;
            var type = root.GetProperty("type").GetString();
            var requestId = root.TryGetProperty("request_id", out var id) ? id.GetString() : null;
            if (type == "authenticate")
            {
                var method = root.GetProperty("method").GetString();
                var valid = method == "basic" && !string.IsNullOrEmpty(Property(root, "username")) && !string.IsNullOrEmpty(Property(root, "password"));
                if (!valid)
                {
                    await SendError(socket, requestId, "unauthorized", "invalid credentials");
                    continue;
                }
                authenticated = true;
                await SendJson(socket, new { v = 1, type = "authenticated", request_id = requestId });
            }
            else if (type == "register_device")
            {
                if (!authenticated)
                {
                    await SendError(socket, requestId, "unauthorized", "authenticate first");
                    continue;
                }
                var deviceId = $"dev_{Guid.NewGuid()}";
                var wsToken = $"wst_{Guid.NewGuid()}";
                var expiresAt = DateTimeOffset.UtcNow.AddHours(1);
                devices[wsToken] = deviceId;
                deviceExpiries[wsToken] = expiresAt;
                clients[socket] = deviceId;
                registered = true;
                await SendJson(socket, new
                {
                    v = 1,
                    type = "device_registered",
                    request_id = requestId,
                    device_id = deviceId,
                    ws_token = wsToken,
                    ws_token_expires_at = expiresAt.ToString("O"),
                    user = new { username = "demo-user", display_name = "Demo User" },
                });
                await SendJson(socket, Hello());
            }
            else if (type == "catch_up")
            {
                if (!registered) await SendError(socket, requestId, "forbidden", "register first");
                else await SendJson(socket, new { v = 1, type = "events", request_id = requestId, events = Array.Empty<object>() });
            }
            else if (type == "update_push_token" || type == "unregister_device")
            {
                if (!registered)
                {
                    await SendError(socket, requestId, "forbidden", "register first");
                    continue;
                }
                if (type == "unregister_device")
                {
                    clients.TryRemove(socket, out _);
                    registered = false;
                }
                await SendJson(socket, new { v = 1, type = "operation_succeeded", request_id = requestId });
            }
        }
    }
});

app.MapPost("/push", async (PushRequest input) =>
{
    var severity = input.Severity is "Warning" or "Critical" ? input.Severity : "Info";
    var message = JsonSerializer.SerializeToUtf8Bytes(new
    {
        v = 1,
        type = "notification",
        @event = new
        {
            id = Guid.NewGuid().ToString(), source = "Custom",
            event_type = string.IsNullOrEmpty(input.EventType) ? "demo" : input.EventType,
            title = input.Title ?? "", body = input.Body ?? "", severity,
            timestamp = DateTimeOffset.UtcNow.ToString("O"), url = input.Url,
            raw_payload = (object?)null,
        },
    });
    var delivered = 0;
    foreach (var client in clients.Keys)
    {
        if (client.State != WebSocketState.Open) continue;
        await client.SendAsync(new ArraySegment<byte>(message), WebSocketMessageType.Text, true, CancellationToken.None);
        delivered++;
    }
    return Results.Json(new { delivered_to = delivered });
});

app.Run("http://0.0.0.0:3930");

static string? Property(JsonElement value, string name) =>
    value.TryGetProperty(name, out var property) ? property.GetString() : null;

static object Hello() => new
{
    v = 1,
    type = "hello",
    server_time = DateTimeOffset.UtcNow.ToString("O"),
    missed_events = 0,
};

static Task SendError(WebSocket socket, string? requestId, string code, string message) => SendJson(socket, new
{
    v = 1,
    type = "error",
    request_id = requestId,
    code,
    message,
    retryable = false,
});

static Task SendJson(WebSocket socket, object value)
{
    var bytes = JsonSerializer.SerializeToUtf8Bytes(value);
    return socket.SendAsync(new ArraySegment<byte>(bytes), WebSocketMessageType.Text, true, CancellationToken.None);
}

public record PushRequest(
    string? Title,
    string? Body,
    string? Severity,
    [property: JsonPropertyName("event_type")] string? EventType,
    string? Url);
