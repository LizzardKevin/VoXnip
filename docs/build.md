# Build VoXnip 0.1.0 on Windows

[English](../README.md) · [简体中文](../README.zh-CN.md) · [日本語](../README.ja.md)

## English

Use Windows 11 x64, PowerShell 7.3 or later, Rust stable for MSVC, the Visual Studio C++ build tools, Windows SDK, Node.js 24, npm, Python 3.12, the Rust documentation component (`rust-docs`) and WebView2. Run the commands below from the repository root. The first build needs network access to fetch dependencies. Portable builds produce a base ZIP. Preparing a second ZIP with a signed, enabled Agent is a separate [packaging step](../tools/release/README.md).

## 简体中文

准备 Windows 11 x64、PowerShell 7.3 或更高版本、Rust 稳定版（MSVC）、Visual Studio C++ 构建工具、Windows SDK、Node.js 24、npm、Python 3.12、Rust 文档组件（`rust-docs`）和 WebView2。在仓库根目录执行下方命令。首次构建需要联网获取依赖。便携构建生成基础版，带 Agent 版需用已签名的插件[另行组装](../tools/release/README.md)。

## 日本語

Windows 11 x64、PowerShell 7.3 以降、Rust 安定版（MSVC）、Visual Studio の C++ ビルドツール、Windows SDK、Node.js 24、npm、Python 3.12、Rust ドキュメント（`rust-docs`）、WebView2 を用意します。リポジトリのルートで以下を実行します。初回は依存関係の取得にネット接続が必要です。ポータブル版のビルドで生成されるのは通常版です。Agent 同梱版には署名済みのプラグインと[追加のパッケージ作業](../tools/release/README.md)が必要です。

```powershell
npm ci --prefix prototype
node desktop/bundle.cjs
node prototype/node_modules/playwright-core/cli.js install chromium --only-shell
node desktop/check-ui.cjs
cargo test --manifest-path desktop/src-tauri/Cargo.toml --locked --release
./desktop/build.ps1 -Portable -OutputDirectory artifacts/portable
```

[Windows checks](../.github/workflows/checks.yml) · [Plugin protocol](../plugins/README.md) · [Agent](../AI-HARNESS.md) · [Visual design](../desktop/design/glass.html)

The desktop program uses Rust, Tauri and native Windows capture windows. The settings UI shares React components and build dependencies from `prototype/`. The other Windows build uses `./desktop/build.ps1`. Use separate Cargo target directories for concurrent builds. Do not distribute an acceptance binary.

## Demo sources

[Pelican Pedal](../tools/demo/pelican.svg) is an original illustration for these demos. [Workflow capture](../tools/demo/workflow/render.cjs) animates the bike until the shortcut cue, records the settings page with test data, and renders annotations using a copy of the native editor with synthetic input. Cursor and shortcut indicators are guides. The local chat fixtures import actual files. The ChatGTP composer and its model label are fictional. No account is connected.

[Ride card sources](../tools/demo/native/material.cjs) recreate the backgrounds for the registration form, ride journal and rider number. The remaining frames came from off-screen editor runs using local components. Generating the backgrounds alone does not run recognition or inference. The GIFs omit audio and shorten waiting time.
