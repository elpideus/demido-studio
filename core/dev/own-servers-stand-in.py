#!/usr/bin/env python3
"""Stand-ins for the model servers people run themselves, on this computer: Ollama, LM Studio, llama.cpp's server and vLLM,
to try Demido's "Your own servers" without a model.

    python3 core/dev/own-servers-stand-in.py 18811 &      Ollama at 18811, LM Studio at 18812, llama.cpp at 18813, vLLM at 18814
    DEMIDO_VAULT=file DEMIDO_HOME=/tmp/demido-trial core/target/debug/demido own-servers add 127.0.0.1:18811

vLLM wants the key "stand-in-key". Each answer thinks first, the way that program tells it, and says what it was asked. A word
comes every 0.05 s, or every 0.4 s when it is asked "slowly". Asked to "fail", it breaks off in the middle. The shapes are
those of the programs' own documentation, read on 2026-12-29. Nothing here reaches the internet.
"""
import json
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

KEY = "stand-in-key"
OLLAMA = {
    "qwen3:8b": {"capabilities": ["completion", "tools", "thinking"], "thinking": {"values": [True, False], "default": True}, "model_info": {"qwen3.context_length": 40960}, "parameters": "num_ctx 4096"},
    "gemma4:e4b": {"capabilities": ["completion", "vision"], "model_info": {"gemma4.context_length": 131072}, "parameters": "num_ctx 32768"},
    "gpt-oss:120b-cloud": {"capabilities": ["completion", "tools", "thinking"], "thinking": {"values": ["low", "medium", "high"], "default": "medium"}, "model_info": {"gptoss.context_length": 131072},
                           "remote_model": "gpt-oss:120b", "remote_host": "https://ollama.com:443"},
    "nomic-embed-text:latest": {"capabilities": ["embedding"]},
}
LMSTUDIO = [
    {"type": "llm", "key": "qwen/qwen3-30b-a3b-2507", "display_name": "Qwen3 30B A3B 2507", "max_context_length": 262144, "loaded_instances": [{"id": "qwen/qwen3-30b-a3b-2507", "config": {"context_length": 32768}}],
     "capabilities": {"vision": False, "trained_for_tool_use": True}},
    {"type": "llm", "key": "openai/gpt-oss-20b", "display_name": "gpt-oss 20B", "max_context_length": 131072, "loaded_instances": [],
     "capabilities": {"vision": False, "trained_for_tool_use": True, "reasoning": {"allowed_options": ["low", "medium", "high"], "default": "low"}}},
    {"type": "embedding", "key": "text-embedding-nomic-embed-text-v1.5", "display_name": "Nomic Embed", "max_context_length": 2048, "loaded_instances": []},
]


def said_by(kind, path, body):
    """What a program says at an address about itself. None: nothing is there."""
    models = lambda names, **more: {"object": "list", "data": [{"id": n, "object": "model", **more} for n in names]}
    if kind == "ollama":
        return {"/v1/models": lambda: models(OLLAMA, owned_by="library"), "/api/version": lambda: {"version": "0.41.0"}, "/api/ps": lambda: {"models": []},
                "/api/tags": lambda: {"models": [{"name": n, "model": n, "digest": n, "size": 5_000_000_000, "details": {}, **{k: v for k, v in m.items() if k in ("capabilities", "remote_model", "remote_host")}} for n, m in OLLAMA.items()]},
                "/api/show": lambda: OLLAMA.get(body.get("model"))}.get(path, lambda: None)()
    if kind == "lm-studio":
        return {"/v1/models": lambda: models([m["key"] for m in LMSTUDIO], owned_by="organization_owner"), "/api/v1/models": lambda: {"models": LMSTUDIO}}.get(path, lambda: {"error": f"Unexpected endpoint or method. ({path})"})()
    if kind == "llama-cpp":
        return {"/v1/models": lambda: models(["/models/gemma-4-e4b-Q4_K_M.gguf"], owned_by="llamacpp", meta={"n_ctx_train": 131072}),
                "/props": lambda: {"default_generation_settings": {"n_ctx": 24576}, "modalities": {"vision": True}, "chat_template": "{% if enable_thinking %}<think>{% endif %}"}}.get(path, lambda: None)()
    return {"/v1/models": lambda: models(["Qwen/Qwen3-8B"], owned_by="vllm", max_model_len=40960)}.get(path, lambda: None)()


def server(kind, port):
    class Handler(BaseHTTPRequestHandler):
        def log_message(self, *_):
            pass

        def give(self, status, said):
            body = json.dumps(said).encode()
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            self.do_POST()

        def do_POST(self):
            body = json.loads(self.rfile.read(int(self.headers.get("Content-Length") or 0)) or b"{}")
            path = self.path.split("?")[0]
            print(kind, self.command, self.path, "with a key" if self.headers.get("Authorization") else "", flush=True)
            if kind == "vllm" and self.headers.get("Authorization") != f"Bearer {KEY}":
                return self.give(401, {"error": "Unauthorized"})
            if path == "/v1/chat/completions":
                return self.answer(body)
            said = said_by(kind, path, body)
            return self.give(404, {"detail": "Not Found"}) if said is None else self.give(200, said)

        def answer(self, body):
            last = next((m["content"] for m in reversed(body["messages"]) if m["role"] == "user"), "")
            words = last if isinstance(last, str) else " ".join(p.get("text", "(a picture)") for p in last)
            asked = [line for line in words.strip().splitlines() if line.strip()][-1][:200]
            shape = ((body.get("response_format") or {}).get("json_schema") or {}).get("schema")
            if shape:
                # A decision: the first thing the shape allows, or a name for the conversation.
                props = shape.get("properties", {})
                reply = {"title": "A talk with a stand-in", "tags": ["trial"]} if "title" in props else {"tool": "none", "args": {}}
                pieces = [{"content": json.dumps(reply)}]
            else:
                field = {"ollama": "reasoning", "lm-studio": "reasoning_content", "llama-cpp": "reasoning_content"}.get(kind)
                thought = f"They said: {asked}. I say it back. "
                pieces = [{field: w + " "} for w in thought.split()] if field else [{"content": w + " "} for w in f"<think>{thought}</think>".split()]
                pieces += [{"content": w + " "} for w in f"This is the stand-in for **{kind}**, as {body['model']}. You said: {asked}".split()]
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.end_headers()
            tell = lambda event: (self.wfile.write(f"data: {json.dumps(event)}\n\n".encode()), self.wfile.flush())
            try:
                for n, delta in enumerate(pieces):
                    if "fail" in asked and not shape and n > len(pieces) - 5:
                        return self.connection.close()
                    tell({"choices": [{"index": 0, "delta": delta, "finish_reason": None}]})
                    time.sleep(0 if shape else 0.4 if "slowly" in asked else 0.05)
                tell({"choices": [{"index": 0, "delta": {}, "finish_reason": "stop"}]})
                tell({"choices": [], "usage": {"prompt_tokens": 120, "completion_tokens": len(pieces), "total_tokens": 120 + len(pieces)}})
                self.wfile.write(b"data: [DONE]\n\n")
            except (BrokenPipeError, ConnectionResetError):
                print(kind, "was stopped", flush=True)

    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()


if __name__ == "__main__":
    first = int(sys.argv[1]) if len(sys.argv) > 1 else 18811
    for n, kind in enumerate(["ollama", "lm-studio", "llama-cpp", "vllm"]):
        print(f"{kind} at 127.0.0.1:{first + n}", flush=True)
        threading.Thread(target=server, args=(kind, first + n), daemon=True).start()
    threading.Event().wait()
