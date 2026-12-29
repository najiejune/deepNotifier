// Dependency: Crow and Boost; compile as C++17.
#include "crow.h"
#include <boost/uuid/uuid_generators.hpp>
#include <boost/uuid/uuid_io.hpp>
#include <ctime>
#include <mutex>
#include <unordered_map>

using namespace crow;
std::mutex stateMutex;
std::unordered_map<websocket::connection*, std::string> clients;
std::unordered_map<std::string, std::string> devices;
std::unordered_map<std::string, std::time_t> deviceExpiries;

std::string timestamp(std::time_t t) {
    char text[32]; std::strftime(text, sizeof(text), "%Y-%m-%dT%H:%M:%SZ", std::gmtime(&t));
    return text;
}

std::string now() {
    return timestamp(std::time(nullptr));
}

std::string wsTokenExpiry() {
    return timestamp(std::time(nullptr) + 3600);
}

json::wvalue message(const std::string& type, const std::string& requestId = "") {
    json::wvalue result;
    result["v"] = 1; result["type"] = type;
    if (!requestId.empty()) result["request_id"] = requestId;
    return result;
}

json::wvalue hello() {
    auto result = message("hello");
    result["server_time"] = now(); result["missed_events"] = 0;
    return result;
}

void error(websocket::connection& conn, const std::string& requestId, const std::string& code, const std::string& text) {
    auto result = message("error", requestId);
    result["code"] = code; result["message"] = text; result["retryable"] = false;
    conn.send_text(result.dump());
}

int main() {
    SimpleApp app;
    CROW_WEBSOCKET_ROUTE(app, "/api/v1/ws")
        .onopen([](websocket::connection& conn) {
            const char* token = conn.get_request().url_params.get("token");
            if (!token || !*token) {
                auto required = message("auth_required");
                required["method"] = "basic";
                conn.send_text(required.dump()); return;
            }
            std::lock_guard<std::mutex> lock(stateMutex);
            auto device = devices.find(token);
            if (device == devices.end() || deviceExpiries[token] <= std::time(nullptr)) {
                error(conn, "", "unauthorized", "invalid ws_token"); conn.close(); return;
            }
            clients[&conn] = device->second;
            conn.send_text(hello().dump());
        })
        .onmessage([](websocket::connection& conn, const std::string& data, bool) {
            auto input = json::load(data);
            if (!input) { error(conn, "", "invalid_request", "invalid JSON"); return; }
            std::string type = input["type"].s();
            std::string requestId = input.has("request_id") ? input["request_id"].s() : "";
            if (type == "authenticate") {
                std::string method = input["method"].s();
                bool valid = method == "basic" && input["username"].s().size() > 0 && input["password"].s().size() > 0;
                if (!valid) {
                    error(conn, requestId, "unauthorized", "invalid credentials"); return;
                }
                std::lock_guard<std::mutex> lock(stateMutex);
                clients[&conn] = "authenticated";
                conn.send_text(message("authenticated", requestId).dump()); return;
            }
            if (type == "register_device") {
                std::lock_guard<std::mutex> lock(stateMutex);
                if (clients[&conn] != "authenticated") {
                    error(conn, requestId, "unauthorized", "authenticate first"); return;
                }
                std::string deviceId = "dev_" + boost::uuids::to_string(boost::uuids::random_generator()());
                std::string wsToken = "wst_" + boost::uuids::to_string(boost::uuids::random_generator()());
                devices[wsToken] = deviceId; clients[&conn] = deviceId;
                deviceExpiries[wsToken] = std::time(nullptr) + 3600;
                auto result = message("device_registered", requestId);
                result["device_id"] = deviceId; result["ws_token"] = wsToken;
                result["ws_token_expires_at"] = wsTokenExpiry();
                result["user"]["username"] = "demo-user"; result["user"]["display_name"] = "Demo User";
                conn.send_text(result.dump()); conn.send_text(hello().dump()); return;
            }
            if (type == "catch_up") {
                auto result = message("events", requestId);
                result["events"] = json::wvalue::list(); conn.send_text(result.dump()); return;
            }
            if (type == "update_push_token" || type == "unregister_device") {
                conn.send_text(message("operation_succeeded", requestId).dump());
            }
        })
        .onclose([](websocket::connection& conn, const std::string&, uint16_t) {
            std::lock_guard<std::mutex> lock(stateMutex); clients.erase(&conn);
        });

    CROW_ROUTE(app, "/push").methods("POST"_method)([](const request& req) {
        auto input = json::load(req.body);
        json::wvalue event;
        event["id"] = boost::uuids::to_string(boost::uuids::random_generator()());
        event["source"] = "Custom"; event["event_type"] = "demo";
        event["title"] = input["title"].s(); event["body"] = input["body"].s();
        event["severity"] = input.has("severity") ? input["severity"].s() : "Info";
        event["timestamp"] = now(); event["raw_payload"] = nullptr;
        auto message = json::wvalue();
        message["v"] = 1; message["type"] = "notification"; message["event"] = std::move(event);
        std::lock_guard<std::mutex> lock(stateMutex);
        for (const auto& [client, deviceId] : clients) {
            if (deviceId != "authenticated") client->send_text(message.dump());
        }
        return response(204);
    });
    app.port(3930).multithreaded().run();
}
