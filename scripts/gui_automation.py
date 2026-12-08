#!/usr/bin/env python3
"""向运行中的 Kk Novel Ai 发送一条 UI 自动化命令。

用法：
  python scripts/gui_automation.py status
  python scripts/gui_automation.py snapshot
  python scripts/gui_automation.py navigate '{"nav":"plan"}'
  python scripts/gui_automation.py click '{"text":"设定"}'
  python scripts/gui_automation.py click '{"text":"总谱"}'
  python scripts/gui_automation.py set '{"selector":"input[placeholder*=书名]","value":"新书名"}'
  python scripts/gui_automation.py press '{"key":"Enter"}'

依赖：GUI 进程已启动（%APPDATA%/kk_novel_ai/ipc.json 存在）。
"""
import json
import os
import socket
import sys

TIMEOUT = 20


def endpoint_path() -> str:
    base = os.environ.get("APPDATA") or os.path.expanduser("~")
    return os.path.join(base, "kk_novel_ai", "ipc.json")


def main() -> int:
    if len(sys.argv) < 2:
        print(__doc__)
        return 2
    op = sys.argv[1]
    args = {}
    if len(sys.argv) > 2:
        raw = sys.argv[2]
        if raw.strip().startswith("{"):
            args = json.loads(raw)
        else:
            # 友好写法：nav=plan text=设定 value=xxx；值尽量按 JSON 解析
            for part in sys.argv[2:]:
                key, sep, val = part.partition("=")
                if not sep:
                    continue
                try:
                    parsed = json.loads(val)
                except json.JSONDecodeError:
                    parsed = val
                args[key] = parsed
    try:
        with open(endpoint_path(), encoding="utf-8") as f:
            ep = json.load(f)
    except OSError as exc:
        print(f"找不到 ipc.json（GUI 未启动？）：{exc}", file=sys.stderr)
        return 1

    req = {"id": "gui-automation", "token": ep["token"], "cmd": "ui", "op": op}
    if args:
        req["args"] = args

    with socket.create_connection((ep.get("host", "127.0.0.1"), int(ep["port"])), timeout=TIMEOUT) as s:
        s.sendall((json.dumps(req, ensure_ascii=False) + "\n").encode("utf-8"))
        buf = b""
        while not buf.endswith(b"\n"):
            chunk = s.recv(65536)
            if not chunk:
                break
            buf += chunk
    text = buf.decode("utf-8", "replace").strip()
    try:
        print(json.dumps(json.loads(text), ensure_ascii=False, indent=2))
    except json.JSONDecodeError:
        print(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
