// Dependencies: spring-boot-starter-web, spring-boot-starter-websocket; Java 17+
import com.fasterxml.jackson.databind.ObjectMapper;
import org.springframework.boot.*;
import org.springframework.boot.autoconfigure.*;
import org.springframework.web.bind.annotation.*;
import org.springframework.web.socket.*;
import org.springframework.web.socket.config.annotation.*;
import org.springframework.web.socket.handler.TextWebSocketHandler;
import java.time.Instant;
import java.util.*;
import java.util.concurrent.CopyOnWriteArraySet;

@SpringBootApplication
@EnableWebSocket
@RestController
public class Main implements WebSocketConfigurer {
    static final ObjectMapper JSON = new ObjectMapper();
    private final DemoSocket socket = new DemoSocket();

    public static void main(String[] args) {
        SpringApplication.run(Main.class, "--server.port=3930");
    }

    public void registerWebSocketHandlers(WebSocketHandlerRegistry registry) {
        registry.addHandler(socket, "/api/v1/ws").setAllowedOrigins("*");
    }

    @PostMapping("/push")
    void push(@RequestBody Map<String, String> input) throws Exception {
        Map<String, Object> event = new HashMap<>();
        event.put("id", UUID.randomUUID().toString());
        event.put("source", "Custom"); event.put("event_type", "demo");
        event.put("title", input.get("title")); event.put("body", input.get("body"));
        event.put("severity", input.getOrDefault("severity", "Info"));
        event.put("timestamp", Instant.now().toString()); event.put("raw_payload", null);
        event.put("url", input.get("url"));
        socket.broadcast(JSON.writeValueAsString(Map.of(
            "v", 1, "type", "notification", "event", event)));
    }
}

class DemoSocket extends TextWebSocketHandler {
    private final Set<WebSocketSession> sessions = new CopyOnWriteArraySet<>();
    private final Map<String, String> devices = new HashMap<>();
    private final Map<String, Instant> deviceExpiries = new HashMap<>();

    private void send(WebSocketSession session, Map<String, Object> message) throws Exception {
        if (session.isOpen()) session.sendMessage(new TextMessage(Main.JSON.writeValueAsString(message)));
    }

    private Map<String, Object> message(String type, String requestId) {
        Map<String, Object> result = new HashMap<>();
        result.put("v", 1); result.put("type", type);
        if (requestId != null) result.put("request_id", requestId);
        return result;
    }

    private void error(WebSocketSession session, String requestId, String code, String text) throws Exception {
        Map<String, Object> result = message("error", requestId);
        result.put("code", code); result.put("message", text); result.put("retryable", false);
        send(session, result);
    }

    private Map<String, Object> hello() {
        Map<String, Object> result = message("hello", null);
        result.put("server_time", Instant.now().toString()); result.put("missed_events", 0);
        return result;
    }

    public void afterConnectionEstablished(WebSocketSession session) throws Exception {
        String query = session.getUri() == null ? "" : session.getUri().getQuery();
        String token = Arrays.stream(query == null ? new String[0] : query.split("&"))
            .filter(part -> part.startsWith("token=")).map(part -> part.substring(6)).findFirst().orElse("");
        if (!token.isEmpty()) {
            String deviceId = devices.get(token);
            if (deviceId == null || !deviceExpiries.get(token).isAfter(Instant.now())) {
                error(session, null, "unauthorized", "invalid ws_token"); session.close(); return;
            }
            session.getAttributes().put("device_id", deviceId);
            sessions.add(session);
            send(session, hello());
        } else {
            send(session, Map.of("v", 1, "type", "auth_required", "method", "basic"));
        }
    }

    protected void handleTextMessage(WebSocketSession session, TextMessage text) throws Exception {
        Map<String, Object> input = Main.JSON.readValue(text.getPayload(), Map.class);
        String type = (String) input.get("type");
        String requestId = (String) input.get("request_id");
        if (type.equals("authenticate")) {
            boolean valid = input.get("method").equals("basic") && input.get("username") != null && input.get("password") != null;
            if (!valid) {
                error(session, requestId, "unauthorized", "invalid credentials"); return;
            }
            session.getAttributes().put("authenticated", true);
            send(session, message("authenticated", requestId)); return;
        }
        if (type.equals("register_device")) {
            if (!Boolean.TRUE.equals(session.getAttributes().get("authenticated"))) {
                error(session, requestId, "unauthorized", "authenticate first"); return;
            }
            String deviceId = "dev_" + UUID.randomUUID();
            String wsToken = "wst_" + UUID.randomUUID();
            Instant expiresAt = Instant.now().plusSeconds(3600);
            devices.put(wsToken, deviceId);
            deviceExpiries.put(wsToken, expiresAt);
            session.getAttributes().put("device_id", deviceId);
            sessions.add(session);
            Map<String, Object> result = message("device_registered", requestId);
            result.put("device_id", deviceId); result.put("ws_token", wsToken);
            result.put("ws_token_expires_at", expiresAt.toString());
            result.put("user", Map.of("username", "demo-user", "display_name", "Demo User"));
            send(session, result); send(session, hello()); return;
        }
        if (type.equals("catch_up")) {
            Map<String, Object> result = message("events", requestId);
            result.put("events", List.of()); send(session, result); return;
        }
        if (type.equals("update_push_token") || type.equals("unregister_device")) {
            if (session.getAttributes().get("device_id") == null) {
                error(session, requestId, "forbidden", "register first"); return;
            }
            if (type.equals("unregister_device")) session.getAttributes().remove("device_id");
            send(session, message("operation_succeeded", requestId));
        }
    }

    public void afterConnectionClosed(WebSocketSession session, CloseStatus status) {
        sessions.remove(session);
    }

    void broadcast(String message) throws Exception {
        for (WebSocketSession session : sessions) {
            if (session.isOpen() && session.getAttributes().get("device_id") != null) {
                session.sendMessage(new TextMessage(message));
            }
        }
    }
}
