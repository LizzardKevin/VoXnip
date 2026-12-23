# 未签名社区示例 · 图片文字识别

这个 C++ 示例演示如何独立提供 [图片文字识别](../../README.md)。标识为 `org.example.reader`，发布者为 `Example Reader`。名称由示例自行填写，无法证明来源。只导入自己构建或已确认来源的包。发布自己的插件时，请换用自己的标识和发布者名称。

程序只接收一张选区 PNG，在内存中调用 Windows 离线文字识别。优先使用已安装的简体中文识别器，否则使用系统为当前用户匹配的识别器。运行环境为 Windows x64，无需安装 Rust、Python 或独立模型。

## 构建和打包

构建机需要 Visual Studio 2022 的 C++ 桌面开发工具、Windows SDK 和 Python 3.12 或更高版本。在仓库根目录打开 PowerShell 7，执行以下命令。

```powershell
./plugins/examples/reader/build.cmd
$out = '.local/example-reader'
python plugins/pack.py --spec plugins/examples/reader/plugin.json --exe "$out/reader.exe" --out "$out/reader-0.1.1.vxplugin"
```

可直接用含有文字的本地图片测试程序。以下命令在标准输入中传递原始图片字节。

```powershell
python -c "import subprocess, sys; subprocess.run(['.local/example-reader/reader.exe'], stdin=open(sys.argv[1], 'rb'), check=True)" "sample.png"
```

结果是一行 JSON。识别到的多行文字保存在 `text` 字段中，空字符串表示未检出文字。`unavailable` 表示没有可用的系统识别器，`failed` 表示图片无效或处理失败。

## 验证独立更新

下面用同一个程序生成只改变版本号的旧版测试包。临时声明放在输出目录，原始文件保持不变。

```powershell
$spec = Get-Content -Raw plugins/examples/reader/plugin.json | ConvertFrom-Json
$spec.version = '0.1.0'
$spec.license = '../../LICENSE'
$spec | ConvertTo-Json -Depth 5 | Set-Content -Encoding utf8NoBOM "$out/plugin-0.1.0.json"
python plugins/pack.py --spec "$out/plugin-0.1.0.json" --exe "$out/reader.exe" --out "$out/reader-0.1.0.vxplugin"
```

在支持开放插件的同一份主程序中，先导入 0.1.0，选择「社区文字识别示例」识别一张图片。再导入 0.1.1，核对版本和识别结果。最后切回原来的识别插件，卸载示例，确认原插件仍能识别。
