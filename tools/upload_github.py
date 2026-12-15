# -*- coding: utf-8 -*-
"""把项目源码作为一个初始提交推到 GitHub（不需要本地 git）

用法：
    set GITHUB_TOKEN=ghp_xxx
    python tools/upload_github.py veacon/WechatNotify "提交说明"

走 Git Data API：blobs -> tree -> commit -> ref，一次提交全部文件。
"""
import base64
import json
import os
import sys
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# 不传的东西（等价于 .gitignore 的效果）
SKIP_DIRS = {".git", ".venv", "build", "dist", "screenshots", "__pycache__", ".idea", ".vscode"}
SKIP_NAMES = {
    "gen_assets.py", "@AutomationLog.txt", "demo_toast.png",
    "config.json", "known_groups.json", "gate_cache.json",
    "使用说明.md",
}
SKIP_SUFFIX = {".spec", ".pyc", ".pyo", ".exe", ".pdb", ".log"}
SKIP_REL = {"assets/icon_raw.png"}
# tools 下只保留这几个，其余是排查用的临时脚本
ALLOW_TOOLS = {"gen_icon.py", "_test_fresh.py", "_test_filter.py",
               "render_settings2.py", "upload_github.py"}

API = "https://api.github.com"
TOKEN = os.environ.get("GITHUB_TOKEN", "").strip()


def api(path, payload=None, method=None):
    url = API + path
    data = json.dumps(payload).encode() if payload is not None else None
    last = None
    for attempt in range(3):
        req = urllib.request.Request(url, data=data, method=method or ("POST" if data else "GET"))
        req.add_header("Authorization", f"token {TOKEN}")
        req.add_header("Accept", "application/vnd.github+json")
        req.add_header("User-Agent", "wechat-notify-upload")
        if data:
            req.add_header("Content-Type", "application/json")
        try:
            with urllib.request.urlopen(req, timeout=90) as r:
                body = r.read()
                return json.loads(body) if body else {}
        except urllib.error.HTTPError as e:
            detail = e.read().decode("utf-8", "replace")[:500]
            if e.code in (500, 502, 503, 504) and attempt < 2:
                time.sleep(1.5 * (attempt + 1))
                last = e
                continue
            raise SystemExit(f"HTTP {e.code} {path}\n{detail}") from None
        except (urllib.error.URLError, ConnectionResetError, TimeoutError) as e:
            last = e
            if attempt < 2:
                time.sleep(1.5 * (attempt + 1))
                continue
            raise SystemExit(f"网络错误 {path}: {e}") from None
    raise SystemExit(f"重试仍失败 {path}: {last}")


def walk_files():
    out = []
    for base, dirs, files in os.walk(ROOT):
        dirs[:] = [d for d in dirs if d not in SKIP_DIRS]
        for name in files:
            p = Path(base) / name
            rel = p.relative_to(ROOT).as_posix()
            if name in SKIP_NAMES or p.suffix.lower() in SKIP_SUFFIX or rel in SKIP_REL:
                continue
            if rel.startswith("assets/demo/"):
                continue          # 演示头像不随仓库分发
            if rel.startswith("tools/") and name not in ALLOW_TOOLS:
                continue
            out.append((rel, p))
    return sorted(out)


def main():
    if len(sys.argv) < 3:
        raise SystemExit("用法: python upload_github.py <owner/repo> <提交说明>")
    if not TOKEN:
        raise SystemExit("缺少环境变量 GITHUB_TOKEN")

    repo = sys.argv[1]
    message = sys.argv[2]
    files = walk_files()
    print(f"待上传 {len(files)} 个文件")

    # 1) 已存在的远端文件（用于覆盖更新，而不是报冲突）
    existing = {}
    try:
        info = api(f"/repos/{repo}")
        branch = info.get("default_branch") or "main"
    except SystemExit:
        branch = "main"
    try:
        tree = api(f"/repos/{repo}/git/trees/{branch}?recursive=1")
        for item in tree.get("tree", []):
            if item.get("type") == "blob":
                existing[item["path"]] = item["sha"]
    except SystemExit:
        existing = {}
    print(f"远端分支 {branch}，已有 {len(existing)} 个文件")

    # 2) 上传 blob
    entries = []
    for rel, p in files:
        raw = p.read_bytes()
        sha = api(
            f"/repos/{repo}/git/blobs",
            {"content": base64.b64encode(raw).decode(), "encoding": "base64"},
        )["sha"]
        entries.append({"path": rel, "mode": "100644", "type": "blob", "sha": sha})
        print(f"  + {rel} ({len(raw)/1024:.1f} KB)")
        time.sleep(0.15)

    # 3) tree / 4) commit / 5) ref
    tree_sha = api(f"/repos/{repo}/git/trees", {"tree": entries})["sha"]
    parents = []
    try:
        parents = [api(f"/repos/{repo}/git/ref/heads/{branch}")["object"]["sha"]]
    except SystemExit:
        parents = []
    commit_payload = {"message": message, "tree": tree_sha}
    if parents:
        commit_payload["parents"] = parents
    commit_sha = api(f"/repos/{repo}/git/commits", commit_payload)["sha"]

    if parents:
        api(f"/repos/{repo}/git/refs/heads/{branch}", {"sha": commit_sha, "force": True}, "PATCH")
    else:
        api(f"/repos/{repo}/git/refs", {"ref": f"refs/heads/{branch}", "sha": commit_sha})

    print(f"完成: https://github.com/{repo}  提交 {commit_sha[:7]}")


if __name__ == "__main__":
    main()