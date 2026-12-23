# VoXnip 便携包和桌面更新资源

在 Windows 上使用 Python 3.12 或更高版本，从仓库根目录运行。打包工具只在本机生成文件，不执行输入程序，也不上传资源。

## 制作 0.1.0 两种便携包

准备已审查的 `desktop/build.ps1 -Portable` 产出的基础 ZIP、匹配的官方签名 Agent 文件、Rust 工具链和已缓存的插件宿主锁定依赖。分别将输入路径赋给 `$baseZip` 和 `$agent`，用独立核对过的 SHA-256 填入 `$baseHash` 和 `$agentHash`。输出目录应与输入目录分开。

```powershell
python -B tools/release/pack_portable.py $baseZip $agent artifacts/portable-pair `
  --base-sha256 $baseHash --agent-sha256 $agentHash
```

工具保留程序、项目许可、界面许可和第三方声明，用 [desktop/portable.txt](../../desktop/portable.txt) 更新说明。它在临时目录中调用[插件宿主](../../desktop/plugin-host/examples/prepare_agent.rs)验签并安装，再把两份 ZIP 分别解压，复核程序版本、便携标记、签名、插件文件和启用状态。无需私钥。两包均不含模型和用户配置。

- `VoXnip-0.1.0-windows-x64-portable.zip` 不含 `Data`。
- `VoXnip-0.1.0-windows-x64-portable-with-Agent.zip` 的 `Data` 只包含新建的插件目录、签名回执和 Agent 文件。首次启动无需运行安装程序。`AGENT-TERMS.txt` 来自已验签的 Agent 许可，用户首次使用本地模型前在设置中独立确认。切勿把同意记录或其他个人数据装入发行包。

换目录重打包时，使用相同的输入、说明、依赖和压缩工具版本，可对照输出的文件大小和 SHA-256。升级只替换程序、说明及许可，保留用户自己的 `Data`。有关再发行条件和插件导入方式见[插件说明](../../plugins/README.md)。

构建使用 Python 3.12 和 Rust 文档组件（`rust-docs`）。在 Cargo 缓存就绪后，运行 `python -B tools/release/test_third_party.py` 检查声明生成。升级桌面程序时保留许可文件。重新分发需要确认 Visual Studio 授权、遵守[第 4 节](https://visualstudio.microsoft.com/license-terms/vs2022-ga-community/)和[可再发行目录](https://learn.microsoft.com/visualstudio/releases/2022/redistribution)，保持微软文件及声明不变，要求下游分发者和外部最终用户同意对应条款。独立发布 Agent 须随附其签名包内的第三方声明。变更运行库条款时需同步更新同意记录版本。

## 准备稳定版

更新签名需要 `cryptography`。只使用已审查源码在可信环境构建的普通版和便携版。普通版可取自 `artifacts/M2/VoXnip.exe`，便携版可从同一版本的便携压缩包中提取 `VoXnip/VoXnip.exe`。两次编译可能复用同一构建路径，请分别保留成品。

下例使用版本 `0.1.1`。将 `$keyFile` 指向与客户端信任公钥对应的现有 Windows DPAPI 保护签名文件。由持有该文件的 Windows 账户运行，签名文件保存在仓库和发布目录之外。

```powershell
python tools/release/pack_update.py --version 0.1.1 `
  --desktop artifacts/M2/VoXnip.exe `
  --portable artifacts/portable/VoXnip/VoXnip.exe `
  --out artifacts/update-0.1.1 --key-file $keyFile
```

输出目录须尚未存在。将生成的四个文件原样附到 GitHub 稳定发布 `v0.1.1`，保持文件名和内容不变。

- `VoXnip-0.1.1-windows-x64-desktop.exe`
- `VoXnip-0.1.1-windows-x64-portable.exe`
- `voxnip-update.json`
- `voxnip-update.sig`

工具核对 Windows x64 图形程序、产品名、版本号、正式版标记、两份文件的差异和每份 256 MiB 上限。这些检查用于防止选错文件，文件内标记本身不能证明来源。

格式 1 的清单以 UTF-8 写入，不带 BOM，记录两版的文件名、字节数和小写 SHA-256。签名消息依次为 ASCII 文本 `VoXnip desktop update v1`、一个零字节和清单原始字节。签名文件仅含标准 Base64 编码的 Ed25519 签名。重新排版清单会使签名失效。

## 本地自测

```powershell
python -B tools/release/test_pack_update.py -v
```

测试用 Windows 自带的 .NET Framework 编译器生成模拟程序，以 RFC 8032 第 7.1 节的第一个公开测试向量验签。无需正式签名文件。
