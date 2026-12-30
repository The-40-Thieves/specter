# Builds Specter release binary + MCP Apps and installs the local Antigravity plugin.
$ErrorActionPreference = "Stop"
$repoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $repoRoot

$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
npm run build:mcp-apps
cargo build --release --bin specter

$pluginDir = Join-Path $env:USERPROFILE ".gemini\config\plugins\specter"
$assetsDir = Join-Path $pluginDir "assets"
New-Item -ItemType Directory -Force -Path $assetsDir | Out-Null

$binPath = ($repoRoot -replace '\\', '/') + "/target/release/specter.exe"
$appsPath = ($repoRoot -replace '\\', '/') + "/apps/mcp-apps/dist"
$skillsPath = ($repoRoot -replace '\\', '/') + "/skills"

$utf8NoBom = New-Object System.Text.UTF8Encoding $false

$pluginJson = @{
  name = "specter"
  description = "Enterprise spec-first AI software factory: pipeline gates, Regorus policies, Ed25519 DSSE provenance, SpecterScore analyzer, and interactive MCP Apps."
} | ConvertTo-Json -Depth 4
[System.IO.File]::WriteAllText((Join-Path $pluginDir "plugin.json"), $pluginJson, $utf8NoBom)

$mcpConfigJson = @{
  mcpServers = @{
    specter = @{
      command = $binPath
      args = @("mcp")
      env = @{
        SPECTER_MCP_APPS_DIR = $appsPath
        SPECTER_SKILLS_DIR = $skillsPath
        DATABASE_URL = "postgres://specter_app:specter_dev_app_pw@127.0.0.1:5439/specter"
      }
    }
  }
} | ConvertTo-Json -Depth 5
[System.IO.File]::WriteAllText((Join-Path $pluginDir "mcp_config.json"), $mcpConfigJson, $utf8NoBom)

$logoSvg = @"
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64" fill="none">
  <rect width="64" height="64" rx="14" fill="#111827"/>
  <path d="M32 10L50 20V44L32 54L14 44V20L32 10Z" stroke="#60A5FA" stroke-width="3.5" stroke-linejoin="round"/>
  <path d="M32 22L42 27.5V36.5L32 42L22 36.5V27.5L32 22Z" fill="#60A5FA" fill-opacity="0.25" stroke="#93C5FD" stroke-width="2"/>
  <circle cx="32" cy="32" r="4" fill="#E0F2FE"/>
</svg>
"@
[System.IO.File]::WriteAllText((Join-Path $assetsDir "logo.svg"), $logoSvg, $utf8NoBom)

Write-Output "Installed Specter Antigravity plugin at $pluginDir"
