#requires -Version 7.3
param(
    [switch]$Portable,
    [switch]$OfficialPlugins,
    [string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Split-Path -Parent $PSScriptRoot
$previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
$components = [ordered]@{recognition='Recognition';translate='Translate';redact='Redact';stitch='Stitch';qwen='Agent-llama3'}
$keyFile = Join-Path $env:LOCALAPPDATA 'VoXnip/Signing/voxnip-release-1.dpapi'
Push-Location $root
try {
    # Use the argument separator Cargo expects, including paths with spaces.
    $flags = @()
    if ($previousFlags) { $flags += $previousFlags }
    elseif ($env:RUSTFLAGS) { $flags += $env:RUSTFLAGS -split ' +' }
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
    $flags += "--remap-path-prefix=$cargoHome=rust"
    $flags += "--remap-path-prefix=$root=."
    $flags += "--remap-path-prefix=$HOME=user"
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    if (!(Test-Path -LiteralPath 'prototype/node_modules/.package-lock.json')) {
        npm ci --prefix prototype
    }
    node desktop/bundle.cjs
    # Include the notices in standalone update executables as well as ZIPs.
    $notices = 'desktop/dist/web/THIRD-PARTY-NOTICES.txt'
    foreach ($manifest in @('desktop/src-tauri/Cargo.toml','plugins/qwen/Cargo.toml')) {
        cargo fetch --locked --target x86_64-pc-windows-msvc --manifest-path $manifest
    }
    python -B tools/release/third_party.py --out $notices
    if ((Get-Item -LiteralPath $notices).Length -eq 0) { throw '第三方许可声明为空。' }
    Add-Content -LiteralPath $notices -Value ([Environment]::NewLine + (Get-Content -LiteralPath desktop/dist/UI-LICENSES.txt -Raw)) -Encoding utf8NoBOM
    $target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'desktop/src-tauri/target' }
    $options = @()
    if ($Portable) {
        if ($env:TAURI_CONFIG) { throw '打包前请先取消当前构建的临时 Tauri 配置。' }
        $options = @('--features', 'portable')
    }
    cargo build --manifest-path desktop/src-tauri/Cargo.toml --target-dir $target --release --locked @options
    $binary = Get-Item -LiteralPath (Join-Path $target 'release/voxnip.exe')
    if (!$OutputDirectory) { $OutputDirectory = if ($Portable) { 'artifacts' } else { 'artifacts/M2' } }
    $out = New-Item -ItemType Directory -Path $OutputDirectory -Force
    if ($Portable) {
        # Package only the build output and notices. Never archive an existing user profile.
        $bytes = [IO.File]::ReadAllBytes($binary.FullName)
        if (![Text.Encoding]::ASCII.GetString($bytes).Contains('VoXnip update v1: portable')) {
            throw '便携包混入了其他构建。请使用独立目标目录重新打包。'
        }
        $pe = [BitConverter]::ToInt32($bytes, 0x3c)
        if ([BitConverter]::ToUInt16($bytes, $pe + 4) -ne 0x8664) { throw '便携包需要 Windows x64 构建。' }
        $name = "VoXnip-$($binary.VersionInfo.ProductVersion)-windows-x64-portable"
        $zip = Join-Path $out "$name.zip"
        $temporary = "$zip.$PID.tmp"
        $archive = [IO.Compression.ZipFile]::Open($temporary, 'Create')
        try {
            $stream = $archive.CreateEntry('VoXnip/VoXnip.exe', 'SmallestSize').Open()
            try { $stream.Write($bytes) } finally { $stream.Dispose() }
            $files = [ordered]@{
                '使用说明.txt' = 'desktop/portable.txt'
                'LICENSE.txt' = 'LICENSE'
                'UI-LICENSES.txt' = 'desktop/dist/UI-LICENSES.txt'
                'THIRD-PARTY-NOTICES.txt' = $notices
            }
            foreach ($file in $files.GetEnumerator()) {
                $source = (Get-Item -LiteralPath $file.Value).FullName
                $null = [IO.Compression.ZipFileExtensions]::CreateEntryFromFile(
                    $archive, $source, "VoXnip/$($file.Key)", 'SmallestSize')
            }
        } finally {
            $archive.Dispose()
        }
        [IO.File]::Move($temporary, $zip, $true)
        Get-FileHash -LiteralPath $zip
    } else {
        $exe = Join-Path $out 'VoXnip.exe'
        Copy-Item -LiteralPath $binary.FullName -Destination $exe
        Copy-Item -LiteralPath 'desktop/dist/UI-LICENSES.txt', $notices -Destination $out
        Get-FileHash -LiteralPath $exe
    }
    # Public builds only need the pinned publisher public key. Signing is an
    # explicit local publisher action, never part of the ordinary app build.
    if ($OfficialPlugins) {
        if (!(Test-Path -LiteralPath $keyFile -PathType Leaf)) { throw '未配置本机官方签名凭据。' }
        foreach ($kind in $components.Keys) {
            $manifest = "plugins/$kind/Cargo.toml"
            $spec = "plugins/$kind/plugin.json"
            $version = (Get-Content -LiteralPath $spec -Raw | ConvertFrom-Json).version
            $flagsForPlugin = @('-Clink-arg=/Brepro')
            if ($kind -eq 'qwen') { $flagsForPlugin += '-Ctarget-feature=+crt-static' }
            cargo rustc --manifest-path $manifest --target-dir $target --release --locked --bin "voxnip-$kind" -- @flagsForPlugin
            $engine = (Get-Item -LiteralPath (Join-Path $target "release/voxnip-$kind.exe")).FullName
            $package = Join-Path $out "VoXnip-$($components[$kind])-$version-windows-x64.vxplugin"
            if ($kind -eq 'qwen') {
                $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
                $vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
                $crt = Get-ChildItem -Path "$vs/VC/Redist/MSVC/*/x64/Microsoft.VC143.CRT" -Directory |
                    Sort-Object { [version]$_.Parent.Parent.Name } -Descending | Select-Object -First 1
                if (!$crt) { throw '请安装 Visual Studio x64 C++ 可再发行组件。' }
                foreach ($dll in @('msvcp140.dll','vcruntime140.dll','vcruntime140_1.dll')) {
                    $check = Get-AuthenticodeSignature (Join-Path $crt.FullName $dll)
                    if ($check.Status -ne 'Valid' -or $check.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation') {
                        throw "无法确认微软运行库来源 $dll"
                    }
                }
                python -I plugins/qwen/bundle.py --cache .local/agent-engine --crt $crt.FullName --exe $engine --out $package --key-file $keyFile
            } else {
                python -I plugins/pack.py --spec $spec --exe $engine --out $package --key-file $keyFile
            }
            Get-FileHash -LiteralPath $package
        }
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    Pop-Location
}
