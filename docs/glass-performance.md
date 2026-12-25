# 液态玻璃实测方法

## 保持对照一致

在同一台 Windows 机器、同一块显卡和相同的屏幕缩放上比较。基线是稳定版 0.1.1 的源码 `a819936`。只追加同一份计时测试，不把旧版中用于校验的全屏重绘函数当作基线。不要打开个人截图、操作真实剪贴板或切换用户的当前桌面。

- 截图预览按 3840 × 2160 生成图测量。计时器覆盖输入处理后的绘制、提交和 GDI 刷新。每种操作分别预热后采样。悬停、拖动和画笔常用 384 帧；短提示重复进出 96 帧。默认提示与长笔迹各跑八轮，其他原生预览场景各跑六轮。轮换运行顺序，记录各轮中位数和第 95 百分位，最后取相同统计量的中位数。窗口隐藏时系统可能略过部分显示工作，需另对照独立位图，不把这些时间叫作显示器端到端延迟。
- 屏幕内容变化、移动选区、输入法、编辑或撤销、显示菜单和提示、透明遮盖及工具切换时检查新旧结果，确认没有残影。核对 GPU 与 CPU 玻璃输出的色差，实际导出图中不能出现任何工具栏。颜色采样只读已遮挡的结果。
- 设置窗口取无个人数据的独立 WebView2，使用相同主题、布局、操作次数和帧间隔。分别记录空闲、划过、拖动、切换开关、滚动、导航、调色。CPU 时间、处理器周期、GPU 引擎时间、帧耗时和内存含义不同，不相加。逐项和总计分别取多轮中位数。比较每轮合计时，用同一轮内相同动作的总量，不能平均各项的百分比。
- 外窗由 Windows 合成器处理。把等效 Direct2D 效果图应用到固定输入位图，测量显卡时间戳区间，用于比较一次滤镜开销。不要把这项推断为真实桌面合成器的总用量。不同驱动、分辨率、可见区域、环境负载和刷新率都会影响结果。

## 复测入口

在独立的 Windows 构建目录中按 [构建指南](build.md) 安装依赖、编译界面，再运行以下检查。处理器和显卡计时分开跑，避免与编译、模型推理和录屏同时进行。

```powershell
node desktop/check-lenses.cjs
node desktop/check-ui.cjs
node desktop/check-history.cjs
$m = 'desktop/src-tauri/Cargo.toml'
cargo test --manifest-path $m --release --locked
cargo test --manifest-path $m --release --locked native_preview_cost -- --ignored --test-threads=1 --nocapture
cargo test --manifest-path $m --release --locked native_default_hints -- --ignored --test-threads=1 --nocapture
cargo test --manifest-path $m --release --locked physical_gpu_matches_reference_glass -- --ignored --test-threads=1
cargo test --manifest-path $m --release --locked gpu_lenses_and_native_present -- --ignored --test-threads=1
```

`check-lenses.cjs` 覆盖按压折射、四档缩放、取消、保存失败、键盘和高对比度恢复。运行设置中心的控制层检查时务必保留纯色对照，确认没有额外的全窗动画或 WebGL 循环。独立 WebView2、系统图形计数器和 Direct2D 离屏测量需要对应的本机测试环境；上述命令只覆盖仓库内可复跑的测试。
