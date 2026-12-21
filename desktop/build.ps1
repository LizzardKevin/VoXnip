#requires -Version 7.3
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path -Parent $PSScriptRoot
Push-Location $root
try {
    if (!(Test-Path -LiteralPath 'prototype/node_modules/.package-lock.json')) {
        npm ci --prefix prototype
    }
    node desktop/bundle.cjs
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'desktop/src-tauri/target' }
    cargo build --manifest-path desktop/src-tauri/Cargo.toml --target-dir $target --release --locked
    $out = New-Item -ItemType Directory -Path 'artifacts/M2' -Force
    $exe = Join-Path $out 'VoXnip.exe'
    Copy-Item -LiteralPath (Join-Path $target 'release/voxnip.exe') -Destination $exe
    Get-FileHash -LiteralPath $exe
} finally {
    Pop-Location
}
