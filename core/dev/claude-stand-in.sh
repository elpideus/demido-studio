#!/usr/bin/env bash
# A stand-in for Claude Code, for trying a program's session in a scratch home without anyone's login or plan
# (DECISIONS U40): it answers --version and `auth status` as Claude Code does, and a turn (-p) by calling Demido's own
# make_app or change_window tool on the MCP server Demido gives it (--mcp-config), as Claude Code would, then saying what it did in
# Claude Code's stream of JSON lines. Nothing is sent anywhere but to that Demido.
# Put it where Demido keeps its copy: <home>/programs/claude-code/versions/2.1.330/claude, with a kept.json beside the
# versions folder (core/dev/program-tools-trial.sh does).
set -euo pipefail
case "${1:-}" in
  --version) echo "2.1.330 (Claude Code)"; exit 0 ;;
  auth)
    if [ "${2:-}" = status ]; then printf '{"loggedIn":true,"authMethod":"claude.ai","configDirectory":"%s"}\n' "${CLAUDE_CONFIG_DIR:-}"; fi
    exit 0 ;;
esac
config=""
while [ $# -gt 0 ]; do
  if [ "$1" = "--mcp-config" ]; then config="$2"; shift; fi
  shift
done
url=$(printf '%s' "$config" | sed -n 's/.*"url":"\([^"]*\)".*/\1/p')
# The person's message, as Claude Code is given it on standard input: "window" in it changes Demido's window
# (change_window: a rule of its own that dims the dock's mark, with the person's words), anything else makes an app.
read -r asked || true
say() { printf '%s\n' "$1"; }
say '{"type":"system","subtype":"init","model":"claude-sonnet-stand-in","apiKeySource":"none","session_id":"stand-in","permissionMode":"acceptEdits"}'
page='<!doctype html><html><head><style>body{margin:0;padding:24px;font-family:var(--d-font-family-sans);background:var(--d-color-bg-canvas);color:var(--d-color-text-primary)} li{padding:6px 0} input{font:inherit;padding:6px 8px;border-radius:var(--d-radius-md);border:1px solid var(--d-color-border-default);background:var(--d-color-bg-surface);color:inherit}</style></head><body><h2>To do</h2><form id=f><input id=t placeholder="A new task"></form><ul id=l></ul><script>(async()=>{const s=await demido.use("storage");let items=s?((await s.get("items"))||[]):[];const draw=()=>{const l=document.getElementById("l");l.textContent="";for(const i of items){const li=document.createElement("li");li.textContent=i;l.append(li)}};draw();document.getElementById("f").onsubmit=async(e)=>{e.preventDefault();const t=document.getElementById("t");if(!t.value.trim())return;items.push(t.value.trim());t.value="";draw();if(s)await s.set("items",items)}})()</script></body></html>'
tool=make_app
args=$(python3 -I -c 'import json,sys; print(json.dumps({"name":"To do","icon":"list-todo","asks":["storage"],"description":"A list of things to do, kept by Demido.","page":sys.argv[1]}))' "$page")
case "${asked:-}" in *window*|*Window*)
  tool=change_window
  # The person's words, from the message as Claude Code's stream of JSON gives it: what Demido checks they said.
  args=$(python3 -I -c '
import json, sys
said = sys.argv[1]
try:
    content = json.loads(said)["message"]["content"]
    said = content if isinstance(content, str) else " ".join(p.get("text", "") for p in content if isinstance(p, dict))
except (ValueError, KeyError, TypeError):
    pass
print(json.dumps({"path": "src/styles/changes.css", "said": said.strip(), "text": ".dock__brand { opacity: 0.35; }\n", "summary": "Dimmed the mark at the top of the dock."}))' "$asked") ;;
esac
say "{\"type\":\"assistant\",\"parent_tool_use_id\":null,\"message\":{\"content\":[{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"mcp__demido__$tool\",\"input\":$args}]}}"
answer=""
if [ -n "$url" ]; then
  body=$(python3 -I -c 'import json,sys; print(json.dumps({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":sys.argv[2],"arguments":json.loads(sys.argv[1])}}))' "$args" "$tool")
  answer=$(curl -s -m 3700 -X POST -H 'content-type: application/json' -d "$body" "$url" | python3 -I -c 'import json,sys; r=json.load(sys.stdin)["result"]; print(r["content"][0]["text"])')
fi
result=$(python3 -I -c 'import json,sys; print(json.dumps(sys.argv[1]))' "${answer:-Demido gave no tools}")
say "{\"type\":\"user\",\"parent_tool_use_id\":null,\"message\":{\"content\":[{\"type\":\"tool_result\",\"tool_use_id\":\"toolu_1\",\"content\":[{\"type\":\"text\",\"text\":$result}]}]}}"
say '{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"message_start","message":{}}}'
say '{"type":"stream_event","parent_tool_use_id":null,"event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"(Stand-in for Claude Code) I used Demido'"'"'s '"$tool"'."}}}'
say '{"type":"result","subtype":"success","is_error":false,"result":"done","total_cost_usd":0,"session_id":"stand-in","usage":{}}'
