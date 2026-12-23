---
name: create-voxnip-plugin
description: 为 VoXnip 截语开发、打包、验证或更新 Windows x64 的 .vxplugin 插件。适合将截图选区处理、识别或历史拼接接入现有宿主，也适合排查导入、设置和提供者切换问题。
---

# 制作 VoXnip 插件

先在 VoXnip 仓库中阅读 [插件规范](../../plugins/README.md)。普通选区工具以 [尺寸示例声明](../../plugins/examples/dimensions/plugin.json) 和 [入口代码](../../plugins/examples/dimensions/main.rs) 为起点。只需要可选的手写、文字或二维码识别器时，使用规范中对应的独立能力。需要处理多张历史成图时参考 [拼接示例](../../plugins/stitch/src/main.rs)。

## 选择协议

- 框选后点工具，处理已经遮挡的选区 PNG，优先使用 `selection` 和 `selection-action/1`。清单名称直接显示在截图工具菜单。默认每个进程读取一张 PNG 到结尾，再输出一行 JSON。找不到结果时返回空文字或空候选。
- 需要接收用户从识别结果中选出的文字时，按[选中文字作为输入](../../plugins/README.md#选中文字作为输入)声明 `inputs: ["selection-text/1"]`，在原有 `access` 末尾追加 `selection.text`。仅限格式 2 的 `selection` 和 `translate`，主协议仍为 `selection-action/1`。进程收到 `--selection-text` 参数时只读取一行 JSON，使用其中的 `text` 和相对选区的 `area`，回复区域不得越出该范围。由宿主响应用户点击发起调用，插件之间不直接传图或互相启动。
- 需要翻译时用 `translate` 协议入口，交给宿主调用本机 Agent。不要随包携带用户模型、设置、截图、个人词典或凭据。
- 按 [打包器](../../plugins/pack.py) 的 `INTERFACES` 核对能力和访问列表的顺序，按 [宿主校验](../../desktop/src-tauri/src/plugins/image/action.rs) 检查返回类型、字节和坐标范围。只申请对应协议需要的数据。宿主未提供的标注事件、麦克风数据和新种类入口不能通过新增清单字段开启。
- 使用自己的反向域名、发布者和独立语义化版本，声明实际最低主程序版本。面向当前接口使用格式 2、`host.api = 1`。使用 `settings` 声明选择项或开关，在启动时读取 `VOXNIP_PLUGIN_SETTINGS`。不要执行设置中的命令、链接或识别出的文字。

## 验证最小示例

从仓库根目录使用 Windows x64 Rust 编译器和 Python 3.12 或更高版本。

```powershell
$out = New-Item -ItemType Directory -Force -Path artifacts/plugin-example
rustc --edition 2021 -O plugins/examples/dimensions/main.rs -o "$out/dimensions.exe"
python -B plugins/pack.py --spec plugins/examples/dimensions/plugin.json --exe "$out/dimensions.exe" --out "$out/dimensions.vxplugin"
```

正式制作时复制示例到独立目录，更新入口、许可路径和插件身份。保持 `plugin.json` 中的资源路径相对该文件。让打包器生成文件目录和摘要。未签名包必须经过用户的来源确认。签名仅使用作者已有且明确授权的签名流程，禁止使用官方标识冒充官方插件。

在独立的便携版副本中导入，检查名称、访问范围、设置和菜单入口。用已知尺寸和色块的测试图验证，遮挡后再次运行，确保没有读到遮挡前内容。确认取消、失败、无效回复和停用不会改变原图或草稿。试用升级时提高插件版本，保留标识与发布者，验证切换和回退。交付源码、可导入包、使用方法和实测范围，明确未验证的依赖。

支持文字输入时，另测单字、部分单词、跨行选字、取消和返回越界。确认只选字未点击时不启动接收插件，触发后仅收到所选文字与位置，旧版和未声明的插件仍只收到 PNG。
