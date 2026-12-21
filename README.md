<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/VoXnip-dark.svg">
  <img src="brand/VoXnip.svg" width="360" alt="VoXnip 截语">
</picture>

# VoXnip 截语

免登录的 Windows 桌面截图工具。按下 **Alt+A**，框选后双击即可复制。项目正逐步加入原位标注、语音配图和面向编程助手的图文反馈。

## 现在可以用什么

当前桌面版处于 M2 阶段。打开 `VoXnip.exe` 进入设置中心，关闭设置后仍可从托盘或快捷键截图。

| 想做什么 | 操作 |
| --- | --- |
| 开始截图 | 按 Alt+A 或单击托盘图标，可另设两个组合键和鼠标侧键 |
| 复制选区 | 拖动框选，在选区内双击，或按 Enter |
| 直接复制全屏 | 进入截图后，在尚未框选时双击 |
| 取消 | 按 Esc，保留原剪贴板 |
| 调整或退出 | 右键单击托盘图标 |

运行时可分别接管 Print Screen 和 Win+Shift+S。退出后解除接管。登录自启默认关闭。截图窗口由 Windows 原生代码绘制，设置中心使用 Tauri 和 React。

## 从源码构建

在 Windows 上准备 PowerShell 7.3 或以上、Node.js 24 与 npm、Rust 稳定版（MSVC）、Visual Studio C++ 构建工具、Windows SDK 和 WebView2。进入项目根目录执行以下命令。

```powershell
./desktop/build.ps1
```

桌面程序输出到 `artifacts/M2/VoXnip.exe`。构建脚本会安装前端依赖，首次构建需要联网。测试步骤见 [Windows 检查](.github/workflows/checks.yml)。

[开发路线](ROADMAP.md) 列出了后续版本和验收要求。`desktop/` 是当前桌面程序，`prototype/` 包含界面原型和共用组件。`src/`、`speech/`、`motion/` 和 `agents/` 分别保留早期 Windows 验证程序、离线转写、实况截图样片生成和读取工具。这些验证功能尚未全部接入桌面版。

## 研究参考

以下项目仅用于产品调研和交互对照。VoXnip 没有将它们的源码或可执行文件随仓库分发，也不依赖它们运行。本地 `ref/` 目录不参与构建。

- [RustPin](https://github.com/just4pepsi/RustPin) · 选区工具栏、贴图编辑和设置中心的操作衔接。
- [AirSnip 轻截](https://github.com/bd-dxg/airsnip) · 鼠标侧键、工具栏精简和登录自启状态。
- [Snippy 0.1.2](https://github.com/copypastedusername/snippy/releases/tag/v0.1.2) · 快捷键接管、选区吸附、连续截图和多屏唤醒处理。

## 许可与来源

VoXnip 自有代码使用 [MIT 许可证](LICENSE)。实际采用的第三方组件和标识保留各自的许可及权利声明，包括 [Liquid Glass 的来源](prototype/vendor/liquid-glass/UPSTREAM)与[许可](prototype/vendor/liquid-glass/LICENSE)、[主题图标来源](prototype/vendor/marks/SOURCES)与[许可](prototype/vendor/marks/LICENSE)。主题名称和标识仅用于识别对应主题。

[VoXnip 标志与字标](brand/) 使用矢量路径绘制，中文字形基于 [Noto Sans SC](https://github.com/notofonts/noto-cjk)。
