// Dependency: Mongoose (mongoose.c and mongoose.h).
#include "mongoose.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static struct mg_mgr mgr;
static unsigned long long eventId = 0;
static char latestDevice[64] = "";
static char latestWsToken[64] = "";
static int authenticatedMarker;
static time_t latestWsTokenExpiry = 0;

static const char* now(char text[32]) {
    time_t t = time(NULL);
    strftime(text, 32, "%Y-%m-%dT%H:%M:%SZ", gmtime(&t));
    return text;
}

static const char* wsTokenExpiry(char text[32]) {
    time_t t = time(NULL) + 3600;
    strftime(text, 32, "%Y-%m-%dT%H:%M:%SZ", gmtime(&t));
    return text;
}

static int field(struct mg_str json, const char* path, char* output, size_t size) {
    struct mg_str token;
    int length = mg_json_get(json, path, &token);
    if (length <= 0 || token.len == 0 || token.len >= size) return 0;
    memcpy(output, token.buf, token.len);
    output[token.len] = 0;
    return 1;
}

static void send(struct mg_connection* c, const char* text) {
    mg_ws_send(c, text, strlen(text), WEBSOCKET_OP_TEXT);
}

static void error(struct mg_connection* c, const char* requestId, const char* code, const char* message) {
    char output[1024];
    snprintf(output, sizeof(output),
        "{\"v\":1,\"type\":\"error\",\"request_id\":\"%s\",\"code\":\"%s\",\"message\":\"%s\",\"retryable\":false}",
        requestId ? requestId : "", code, message);
    send(c, output);
}

static void hello(struct mg_connection* c) {
    char output[512], timestamp[32];
    snprintf(output, sizeof(output),
        "{\"v\":1,\"type\":\"hello\",\"server_time\":\"%s\",\"missed_events\":0}", now(timestamp));
    send(c, output);
}

static void eventHandler(struct mg_connection* c, int event, void* data) {
    if (event == MG_EV_HTTP_MSG) {
        struct mg_http_message* hm = data;
        if (mg_http_match_uri(hm, "/api/v1/ws")) {
            char token[128] = "";
            int hasToken = mg_http_get_var(&hm->query, "token", token, sizeof(token)) > 0;
            c->fn_data = hasToken && !strcmp(token, latestWsToken) && time(NULL) < latestWsTokenExpiry ? c : NULL;
            mg_ws_upgrade(c, hm, NULL);
        } else if (mg_http_match_uri(hm, "/push")) {
            char timestamp[32], message[2048];
            int length = snprintf(message, sizeof(message),
                "{\"v\":1,\"type\":\"notification\",\"event\":{"
                "\"id\":\"00000000-0000-4000-8000-%012llx\",\"source\":\"Custom\","
                "\"event_type\":\"demo\",\"title\":\"Deploy completed\","
                "\"body\":\"Build #42 passed\",\"severity\":\"Info\","
                "\"timestamp\":\"%s\",\"raw_payload\":null}}", ++eventId, now(timestamp));
            for (struct mg_connection* p = mgr.conns; p; p = p->next) {
                if (p->is_ws && p->fn_data == p) mg_ws_send(p, message, length, WEBSOCKET_OP_TEXT);
            }
            mg_http_reply(c, 204, "", "");
        } else if (mg_http_match_uri(hm, "/healthz")) {
            mg_http_reply(c, 200, "", "ok");
        } else {
            mg_http_reply(c, 404, "", "");
        }
    } else if (event == MG_EV_WS_OPEN) {
        if (!c->fn_data) {
            char output[256];
            snprintf(output, sizeof(output),
                "{\"v\":1,\"type\":\"auth_required\",\"method\":\"basic\"}");
            send(c, output);
        } else {
            hello(c);
        }
    } else if (event == MG_EV_WS_MSG) {
        struct mg_ws_message* wm = data;
        char type[64] = "", requestId[128] = "", method[32] = "";
        field(wm->data, "$.type", type, sizeof(type));
        field(wm->data, "$.request_id", requestId, sizeof(requestId));
        if (!strcmp(type, "authenticate")) {
            char username[128] = "", password[128] = "";
            field(wm->data, "$.method", method, sizeof(method));
            field(wm->data, "$.username", username, sizeof(username));
            field(wm->data, "$.password", password, sizeof(password));
            int valid = !strcmp(method, "basic") && username[0] && password[0];
            if (!valid) {
                error(c, requestId, "unauthorized", "invalid credentials");
                return;
            }
            c->fn_data = &authenticatedMarker;
            char output[768];
            snprintf(output, sizeof(output),
                "{\"v\":1,\"type\":\"authenticated\",\"request_id\":\"%s\"}", requestId);
            send(c, output);
        } else if (!strcmp(type, "register_device")) {
            if (c->fn_data != &authenticatedMarker) {
                error(c, requestId, "unauthorized", "authenticate first");
                return;
            }
            snprintf(latestDevice, sizeof(latestDevice), "dev_%llu", ++eventId);
            snprintf(latestWsToken, sizeof(latestWsToken), "wst_%llu", eventId);
            latestWsTokenExpiry = time(NULL) + 3600;
            c->fn_data = c;
            char output[1024], expiry[32];
            snprintf(output, sizeof(output),
                "{\"v\":1,\"type\":\"device_registered\",\"request_id\":\"%s\",\"device_id\":\"%s\",\"ws_token\":\"%s\",\"ws_token_expires_at\":\"%s\",\"user\":{\"username\":\"demo-user\",\"display_name\":\"Demo User\"}}",
                requestId, latestDevice, latestWsToken, wsTokenExpiry(expiry));
            send(c, output);
            hello(c);
        } else if (!strcmp(type, "catch_up")) {
            char output[512];
            snprintf(output, sizeof(output),
                "{\"v\":1,\"type\":\"events\",\"request_id\":\"%s\",\"events\":[]}", requestId);
            send(c, output);
        } else if (!strcmp(type, "update_push_token") || !strcmp(type, "unregister_device")) {
            char output[512];
            snprintf(output, sizeof(output),
                "{\"v\":1,\"type\":\"operation_succeeded\",\"request_id\":\"%s\"}", requestId);
            send(c, output);
            if (!strcmp(type, "unregister_device")) c->fn_data = NULL;
        }
    }
}

int main(void) {
    mg_mgr_init(&mgr);
    mg_http_listen(&mgr, "http://0.0.0.0:3930", eventHandler, NULL);
    puts("WSS protocol demo on :3930; add TLS in front");
    for (;;) mg_mgr_poll(&mgr, 1000);
    mg_mgr_free(&mgr);
    return 0;
}
