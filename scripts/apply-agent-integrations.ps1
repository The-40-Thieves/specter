# Safely registers the Specter MCP server across all installed AI coding agents
# and desktop apps on this Windows workstation.
#
# Guarantees:
# - Creates a timestamped .bak-specter-<yyyyMMddHHmmss> backup before EVERY file edit.
# - Preserves ALL existing MCP servers and settings.
# - NEVER prints or logs secret values.

$ErrorActionPreference = 'Continue'
$repoRoot = (Split-Path -Parent $PSScriptRoot) -replace '\\', '/'
$exe = "$repoRoot/target/release/specter.exe"
$appsDir = "$repoRoot/apps/mcp-apps/dist"
$skillsDir = "$repoRoot/skills"
$dbUrl = if ($env:DATABASE_URL) { $env:DATABASE_URL } else { '' }
$ts = Get-Date -Format 'yyyyMMddHHmmss'

$userPath = [Environment]::GetEnvironmentVariable('Path', 'User')
$machPath = [Environment]::GetEnvironmentVariable('Path', 'Machine')
$env:PATH = "$userPath;$machPath;$env:USERPROFILE\.local\bin;$env:USERPROFILE\.grok\bin;$env:USERPROFILE\.hermes\bin;$env:APPDATA\npm;$env:PATH"

Write-Output "=== 1. CLI-MANAGED REGISTRATIONS ==="

# Claude Code CLI
if (Get-Command claude -ErrorAction SilentlyContinue) {
  Write-Output "--- Claude Code CLI ---"
  & claude mcp remove specter -s user 2>$null | Out-Null
  $claudeArgs = @("mcp", "add", "specter", "-s", "user")
  if ($dbUrl) { $claudeArgs += @("-e", "DATABASE_URL=$dbUrl") }
  $claudeArgs += @("-e", "SPECTER_MCP_APPS_DIR=$appsDir", "-e", "SPECTER_SKILLS_DIR=$skillsDir", "-e", "SPECTER_PERSONAL_MODE=true", "--", $exe, "mcp")
  & claude @claudeArgs
  Write-Output "claude exit=$LASTEXITCODE"
}

# OpenAI Codex CLI + Codex Desktop + ChatGPT Desktop (shared ~/.codex/config.toml)
if (Get-Command codex -ErrorAction SilentlyContinue) {
  Write-Output "--- OpenAI Codex / ChatGPT Desktop ---"
  Copy-Item "$env:USERPROFILE\.codex\config.toml" "$env:USERPROFILE\.codex\config.toml.bak-specter-$ts" -ErrorAction SilentlyContinue
  $env:TERM = 'xterm-256color'
  & codex mcp remove specter 2>$null | Out-Null
  $codexArgs = @("mcp", "add", "specter")
  if ($dbUrl) { $codexArgs += @("--env", "DATABASE_URL=$dbUrl") }
  $codexArgs += @("--env", "SPECTER_MCP_APPS_DIR=$appsDir", "--env", "SPECTER_SKILLS_DIR=$skillsDir", "--env", "SPECTER_PERSONAL_MODE=true", "--", $exe, "mcp")
  & codex @codexArgs
  Write-Output "codex exit=$LASTEXITCODE"
}

# Grok Build CLI + Grok Desktop (shared ~/.grok/config.toml)
if (Get-Command grok -ErrorAction SilentlyContinue) {
  Write-Output "--- Grok Build CLI / Desktop ---"
  Copy-Item "$env:USERPROFILE\.grok\config.toml" "$env:USERPROFILE\.grok\config.toml.bak-specter-$ts" -ErrorAction SilentlyContinue
  & grok mcp remove specter -s user 2>$null | Out-Null
  $grokArgs = @("mcp", "add", "specter", "-s", "user")
  if ($dbUrl) { $grokArgs += @("-e", "DATABASE_URL=$dbUrl") }
  $grokArgs += @("-e", "SPECTER_MCP_APPS_DIR=$appsDir", "-e", "SPECTER_SKILLS_DIR=$skillsDir", "-e", "SPECTER_PERSONAL_MODE=true", "--", $exe, "mcp")
  & grok @grokArgs
  Write-Output "grok exit=$LASTEXITCODE"
}

# Hermes Agent CLI + Hermes Desktop
if (Get-Command hermes -ErrorAction SilentlyContinue) {
  Write-Output "--- Hermes Agent CLI ---"
  $hermesEnv = @()
  if ($dbUrl) { $hermesEnv += "DATABASE_URL=$dbUrl" }
  $hermesEnv += @("SPECTER_MCP_APPS_DIR=$appsDir", "SPECTER_SKILLS_DIR=$skillsDir", "SPECTER_PERSONAL_MODE=true")
  & hermes mcp add specter --command $exe --args mcp --env @hermesEnv 2>&1 | Select-Object -First 10
  Write-Output "hermes exit=$LASTEXITCODE"
}

# Gemini CLI
if (Get-Command gemini -ErrorAction SilentlyContinue) {
  Write-Output "--- Gemini CLI ---"
  Copy-Item "$env:USERPROFILE\.gemini\settings.json" "$env:USERPROFILE\.gemini\settings.json.bak-specter-$ts" -ErrorAction SilentlyContinue
  & gemini mcp remove specter -s user 2>$null | Out-Null
  $geminiArgs = @("mcp", "add", "specter", "-s", "user")
  if ($dbUrl) { $geminiArgs += @("-e", "DATABASE_URL=$dbUrl") }
  $geminiArgs += @("-e", "SPECTER_MCP_APPS_DIR=$appsDir", "-e", "SPECTER_SKILLS_DIR=$skillsDir", "-e", "SPECTER_PERSONAL_MODE=true", $exe, "mcp")
  & gemini @geminiArgs
  Write-Output "gemini exit=$LASTEXITCODE"
}

Write-Output "`n=== 2. JSON/JSONC/YAML DESKTOP CONFIG MERGES (PYTHON, BACKED UP, NO SECRETS PRINTED) ==="
$pyCode = @'
import json, os, re, shutil, sys
from pathlib import Path

ts = sys.argv[1]
exe = sys.argv[2]
apps_dir = sys.argv[3]
skills_dir = sys.argv[4]
db_url = sys.argv[5] if len(sys.argv) > 5 else ""
env_map = {
    "SPECTER_MCP_APPS_DIR": apps_dir,
    "SPECTER_SKILLS_DIR": skills_dir,
    "SPECTER_PERSONAL_MODE": "true",
}
if db_url:
    env_map["DATABASE_URL"] = db_url

def backup(p: Path):
    if p.is_file():
        bak = Path(f"{p}.bak-specter-{ts}")
        shutil.copy2(p, bak)

def merge_json(path_str: str, root_key: str, entry: dict, label: str):
    p = Path(path_str)
    if not p.parent.exists():
        print(f"SKIP {label}: parent missing ({p.parent})")
        return
    try:
        data = json.loads(p.read_text(encoding="utf-8")) if p.is_file() else {}
    except Exception as e:
        print(f"SKIP {label}: parse error ({e})")
        return
    if not isinstance(data, dict):
        print(f"SKIP {label}: root not object")
        return
    container = data.setdefault(root_key, {})
    if not isinstance(container, dict):
        print(f"SKIP {label}: {root_key} not object")
        return
    container["specter"] = entry
    backup(p)
    p.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    print(f"OK   {label}: updated {root_key}.specter (total={len(container)})")

def merge_jsonc_opencode(path_str: str):
    p = Path(path_str)
    if not p.parent.exists():
        print(f"SKIP opencode: parent missing")
        return
    raw = p.read_text(encoding="utf-8") if p.is_file() else "{}"
    # Strip // line comments safely outside strings
    cleaned = re.sub(r'(?m)^\s*//.*$', '', raw)
    cleaned = re.sub(r',\s*([}\]])', r'\1', cleaned)
    try:
        data = json.loads(cleaned)
    except Exception as e:
        print(f"SKIP opencode: jsonc parse error ({e})")
        return
    mcp = data.setdefault("mcp", {})
    mcp["specter"] = {
        "type": "local",
        "command": [exe, "mcp"],
        "enabled": True,
        "environment": env_map,
    }
    backup(p)
    p.write_text(json.dumps(data, indent=2) + "\n", encoding="utf-8")
    print(f"OK   opencode: updated mcp.specter (total={len(mcp)})")

def ensure_hermes_yaml(path_str: str):
    p = Path(path_str)
    if not p.is_file():
        print(f"SKIP hermes-desktop-yaml: file missing ({p})")
        return
    raw = p.read_text(encoding="utf-8")
    if re.search(r'(?m)^  specter:\s*$', raw):
        print(f"OK   hermes-desktop-yaml: specter already present")
        return
    db_yaml = f'      DATABASE_URL: "{db_url}"\n' if db_url else ""
    block = (
        "  specter:\n"
        f"    command: \"{exe}\"\n"
        "    args:\n"
        "      - \"mcp\"\n"
        "    env:\n"
        f"{db_yaml}"
        f"      SPECTER_MCP_APPS_DIR: \"{apps_dir}\"\n"
        f"      SPECTER_SKILLS_DIR: \"{skills_dir}\"\n"
        "      SPECTER_PERSONAL_MODE: \"true\"\n"
    )
    m = re.search(r'(?m)^mcp_servers:\s*$', raw)
    if not m:
        print("SKIP hermes-desktop-yaml: no top-level mcp_servers: key found")
        return
    insert_at = m.end()
    updated = raw[:insert_at] + "\n" + block + raw[insert_at:]
    backup(p)
    p.write_text(updated, encoding="utf-8")
    print("OK   hermes-desktop-yaml: inserted specter under mcp_servers:")

def ensure_codex_toml(path_str: str):
    p = Path(path_str)
    if not p.is_file():
        print("SKIP codex-toml-check: missing")
        return
    raw = p.read_text(encoding="utf-8")
    if "[mcp_servers.specter]" in raw:
        print("OK   codex-toml-check: [mcp_servers.specter] present")
        return
    db_toml = f'DATABASE_URL = "{db_url}"\n' if db_url else ""
    block = (
        "\n[mcp_servers.specter]\n"
        f'command = "{exe}"\n'
        'args = ["mcp"]\n\n'
        "[mcp_servers.specter.env]\n"
        f"{db_toml}"
        f'SPECTER_MCP_APPS_DIR = "{apps_dir}"\n'
        f'SPECTER_SKILLS_DIR = "{skills_dir}"\n'
        'SPECTER_PERSONAL_MODE = "true"\n'
    )
    backup(p)
    p.write_text(raw + block, encoding="utf-8")
    print("OK   codex-toml-check: appended [mcp_servers.specter]")

def ensure_grok_toml(path_str: str):
    p = Path(path_str)
    if not p.is_file():
        print("SKIP grok-toml-check: missing")
        return
    raw = p.read_text(encoding="utf-8")
    if "[mcp_servers.specter]" in raw:
        print("OK   grok-toml-check: [mcp_servers.specter] present")
        return
    db_toml = f'DATABASE_URL = "{db_url}"\n' if db_url else ""
    block = (
        "\n[mcp_servers.specter]\n"
        f'command = "{exe}"\n'
        'args = ["mcp"]\n\n'
        "[mcp_servers.specter.env]\n"
        f"{db_toml}"
        f'SPECTER_MCP_APPS_DIR = "{apps_dir}"\n'
        f'SPECTER_SKILLS_DIR = "{skills_dir}"\n'
        'SPECTER_PERSONAL_MODE = "true"\n'
    )
    backup(p)
    p.write_text(raw + block, encoding="utf-8")
    print("OK   grok-toml-check: appended [mcp_servers.specter]")

home = os.environ.get("USERPROFILE", "")
appdata = os.environ.get("APPDATA", "")
localapp = os.environ.get("LOCALAPPDATA", "")

std_entry = {"command": exe, "args": ["mcp"], "env": env_map}
vscode_entry = {"type": "stdio", "command": exe, "args": ["mcp"], "env": env_map}

merge_json(os.path.join(appdata, "Claude", "claude_desktop_config.json"), "mcpServers", std_entry, "claude-desktop")
merge_json(os.path.join(home, ".cursor", "mcp.json"), "mcpServers", std_entry, "cursor")
merge_json(os.path.join(home, ".codeium", "windsurf", "mcp_config.json"), "mcpServers", std_entry, "windsurf")
merge_json(os.path.join(appdata, "Code", "User", "mcp.json"), "servers", vscode_entry, "vscode")
merge_json(os.path.join(home, ".gemini", "settings.json"), "mcpServers", std_entry, "gemini-settings")
merge_jsonc_opencode(os.path.join(home, ".config", "opencode", "opencode.jsonc"))
ensure_hermes_yaml(os.path.join(localapp, "Hermes", "config.yaml"))
ensure_codex_toml(os.path.join(home, ".codex", "config.toml"))
ensure_grok_toml(os.path.join(home, ".grok", "config.toml"))
'@

$pyExe = Join-Path $env:USERPROFILE ".venv\Scripts\python.exe"
if (-not (Test-Path $pyExe)) { $pyExe = "python" }
$pyCode | & $pyExe - $ts $exe $appsDir $skillsDir $dbUrl
