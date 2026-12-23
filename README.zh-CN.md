[English](README.md) · **简体中文** · [日本語](README.ja.md)

> 本分支为 [0.1.1 本地测试版](docs/testing-0.1.1.md)。下方是已发布的 0.1.0 使用说明及下载入口。
>
> 本地版首次点击「下载模型」或「使用模型」时才弹出确认。点「分析选区」直接分析。新版选区翻译支持临时切换语言、自动翻译英日混排，也可从 OCR 中只翻译所选文字。

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/VoXnip-dark.svg">
  <img src="brand/VoXnip.svg" width="300" alt="VoXnip 截语">
</picture>

# 截图，批注，提示修改

截语是一个定位轻量化，替代系统原生组件的截图框架。

现在新的工作流中，语音输入已经陆续成为默认配置，所以我在尝试将语音转写功能融入到这个框架之中。同时windows原生截图工具不够好用，导致相当一部分人挂着微信的一大原因竟然是要用微信的截图工具？而微信的截图工具也不尽如人意，经常出现笔画被移动，甚至批注很多后突然退出截图导致批注丢失的情况。截语希望一次性解决这些问题，轻量化挂在后台，有漂亮的工具界面，实用的功能，以及插件和小参数模型的加入能给提供未来拓展的可能性，成为一站式截图工具。

**0.1.0 · Windows 11 x64 · 便携版**　无需登录，普通用户权限即可使用。设置界面需要 Microsoft Edge WebView2。

| 下载 | 适用场景 |
| --- | --- |
| [基础版 ZIP](https://github.com/LizzardKevin/VoXnip/releases/download/v0.1.0/VoXnip-0.1.0-windows-x64-portable.zip) · 约 4 MB | 框选、标注、复制、保存、贴图和回放。无需插件或模型。 |
| [带 Agent 版 ZIP](https://github.com/LizzardKevin/VoXnip/releases/download/v0.1.0/VoXnip-0.1.0-windows-x64-portable-with-Agent.zip) · 约 51 MB | 在此基础上尝试本地文字和看图功能。签名 Agent 已启用，首次推理前另下载约 3.41 GB 模型。 |

完整解压到新的可写目录，双击 `VoXnip.exe`。使用带 Agent 版时，请保留随包的 `Data` 文件夹。语音转写和其他插件功能都按需单独安装。[版本说明](docs/release-0.1.0.md) · [开发日志](CHANGELOG.md)

## 01 · 最基础的截图批注功能

“鹈鹕的红帽子能再大一点吗？”等鹈鹕骑到合适的位置，按 **Alt+A** 定格画面，框选插画，画一支箭头指向帽子。同时框选画面的时候按住 alt 能智能检测窗口或组件进行快速截取。

![鹈鹕骑车的画面在 Alt+A 后定格，箭头指向红帽子，聊天草稿中保留原话并附上一张截图](docs/media/capture.gif)
<details>
<summary>查看指向红帽子的箭头</summary>

![查看指向红帽子的箭头](docs/media/capture.png)

</details>

## 02 · 多种批注方式

使用圈注+序号的工具，画圈后会自动调取文本框或语音转写，无需从画笔和文本工具来回切换。标记和说明会始终同色，点播放就能回顾复数批注的先后顺序。

在「插件 → 添加组件」安装 SenseVoice，或离线导入语音组件，就能右击画笔、序号或点小三角切换文字与语音模式。无需语音转写也能直接调文本框打字，加速工作流。

![骑行报名页上依次出现标题圈注、报名按钮编号、两条语音转写和标注回放](docs/media/voice.gif)
<details>
<summary>查看两处标记和各自的修改意见</summary>

![查看两处标记和各自的修改意见](docs/media/voice.png)

</details>

## 03 · 把截图、回放和批注交给编程助手

在编程助手的输入框内激活光标后，使用截语进行批注，然后点「实况」可以实现一起放入最终 PNG、回放 MP4 和可编辑说明，可以在设置中调整这项功能。

附件和自动粘贴取决于目标客户端。实测ChatGPT，OpenCode和WeChat均能实现批注后的图片自动粘贴到输入框中。

![模拟的 ChatGTP 编程助手保留已有草稿，导入鹈鹕插画和标注回放，再补上保留红帽子的要求](docs/media/draft.gif)
<details>
<summary>查看草稿中的附件与可编辑说明</summary>

![查看草稿中的附件与可编辑说明](docs/media/draft.png)

</details>

## 04 · 可以自定义工具组件

经常使用自由画笔？使用圈注功能最多？在「标注与工具栏」里点画笔旁的下拉箭头，选「圈注 · 语音」。把画笔拖到第一位，松手放下，Esc 取消拖动。下次截图按 P 就能直接画圈。

部分工具各有普通、文字、语音模式，箭头可选直线或折线。快捷键和贴图复编沿用默认值。截图中临时切换只影响本次编辑。

![设置语音圈注并拖到第一位，再截取鹈鹕骑车的画面，工具栏已选中圈注语音](docs/media/tools.gif)
<details>
<summary>查看画笔的默认模式菜单</summary>

![查看画笔的默认模式菜单](docs/media/tools.png)

</details>

## 05 · 本地小模型 · 实验功能

**我还在探索本地小模型能怎样帮你处理截图。文字精简和选区分析都可能出错，请核对结果。**

带 Agent 版首次打开即可进入「Agent 设置」。首次使用本地模型时，点「查看条款」，阅读并同意微软运行库条款后再点「下载模型」，获取 Qwen3.5-4B 文字模型与视觉扩展。校验完成后可在本机推理。内置 llama.cpp，优先使用显卡，遇到兼容问题可切换「仅使用处理器」。首次加载需要时间。

如果使用语音转写功能，往往没有办法的是不小心就说了很多话，发给agent能够提高熵，优化提示词，但是如果是给其他人类看，过长的文本不利于处理效率，**Compact 会直接替换整个文本框**，即使只选中几个字。开启动效时结果短暂高亮，随时可以通过Ctrl + Z 回退，处理时按 Esc 取消。普通文字任务不读取截图。只有点「分析选区」并确认后，才把已应用标注与遮挡的选区交给本机模型。（功能实用性研究开发中）

![用 Compact 精简鹈鹕骑车给小鸭让路的整段笔记，按一次 Ctrl+Z 恢复原文](docs/media/compact.gif)
<details>
<summary>查看精简后的骑行笔记</summary>

![查看精简后的骑行笔记](docs/media/compact.png)

</details>

## 06 · 拓展功能 · 插件

我们把扩展功能做成插件，是为了让最基础的截图体验足够轻量。只想框选、标注、复制，解压就能用；需要识别文字、长截图等功能时再安装。

有可信的 `.vxplugin` 文件时，到「插件 → 导入插件」。手写识别、图片文字识别、二维码、长截图和贴图增强都需另装。也可以交由自己的coding plan agent去开发符合自己工作需求的组件。基础贴图、标注回放和实况导出已内置。[插件格式与来源核对](plugins/README.md)

![选中骑行号码 PELICAN 2048 后，右下角的按钮变为复制文本](docs/media/ocr.gif)
<details>
<summary>查看选中的骑行号码</summary>

![查看选中的骑行号码](docs/media/ocr.png)

</details>

**基础版想补装 Agent？** 从全新解压的带 Agent 版里导入 `Data/plugins/org.voxnip.qwen/agent3-0.1.0/.approved.vxplugin`。在线安装依赖 GitHub 稳定版另附的插件文件，仅有两份 ZIP 时请使用上述本地方式。

## 常用操作

| 想做什么 | 操作 |
| --- | --- |
| 开始与框选 | Alt+A，可另设两个组合键。Print Screen、Win+Shift+S 可分别开关。按 Alt 吸附，Shift 约束比例，方向键移动 1 像素，按住 Ctrl 移动 10 像素。 |
| 写字 | 点一下手动定字号，拖框自动换行和缩放。Enter 换行，Esc 或 Ctrl+Enter 结束输入。文本框有两种键入方式，单击自由输入以及框选指定文字范围，文字会自动缩放匹配指定空间。 |
| 调整 | Ctrl+Z 撤销，Ctrl+Y 或 Ctrl+Shift+Z 重做。按住空格暂时隐藏工具栏。 |
| 取色、贴图 | 框选前按 C 复制色值。点图钉保留选区，滚轮缩放，按 E 继续编辑。 |
| 复制、保存、取消 | 普通选区 Ctrl+C 只复制图片，选中识别文字时复制文本，Ctrl+S 保存。Esc 先退出当前操作，再取消截图。 |

## 使用前须知

- **草稿与隐私**　微信只尝试粘贴图片。部分微信 4.2 窗口需要在本机核对输入框外观和光标，不识别聊天文字。切换输入位置、密码框、终端或权限不同都可能阻止回填。中途复制了别的内容时先保留新内容。敏感信息建议用纯色实心遮盖，分享前检查最终结果。
- **回放与声音**　回放由保留的标注重建，遮挡从第一帧生效。依赖 Windows 媒体组件。右击播放可保存实况原件，接收端可能只显示 JPEG 封面。默认不含原声。若开启「实况包含原声」，改转写不会改录音。[读取实况原件](agents/read-motion-photo/SKILL.md)
- **迁移与更新**　首次解压与升级不同。升级前退出程序并备份，保留原有 `Data`，不要覆盖里面的设置、模型和插件。默认保存到 `Data/Captures`。登录自启和自动更新默认关闭，退出后释放快捷键。更新只检查带匹配签名资源的稳定版，预发布不会触发。签名可核对来源和完整性。只运行可信插件。
- **主题与许可**　六套主题都微调了图标。软件名称只说明配色灵感，不代表合作或授权。第三方声明见包内 `THIRD-PARTY-NOTICES.txt`。使用或再分发 Agent 的微软运行库须同意并遵守 `AGENT-TERMS.txt`，不使用时可选基础版。
- **开源与致谢**　[MIT](LICENSE) · [源码构建](docs/build.md) · [路线图](ROADMAP.md)。交互参考 [RustPin](https://github.com/just4pepsi/RustPin)、[AirSnip](https://github.com/bd-dxg/airsnip) 和 [Snippy](https://github.com/copypastedusername/snippy)。[Liquid Glass](prototype/vendor/liquid-glass/UPSTREAM)、[Noto Sans SC](https://github.com/notofonts/noto-cjk) 与第三方组件遵循各自许可。
