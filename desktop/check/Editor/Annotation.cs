using static VoXnip.Check.Native;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;

namespace VoXnip.Check;

internal sealed partial class Lab
{
    sealed partial class Editor
    {
        public async Task CheckAnnotation()
        {
            await CheckFastInkAndColors();
            await Key(Keys.T);
            await CheckComposition();
            await CheckOverflow();
            await CheckTextHistory();
            await CheckTyping();
            await CheckNumberText();
            await CheckCircleAndExport();
        }

        private async Task CheckFastInkAndColors()
        {
            await Key(Keys.P);
            Preview("02-pen");
            // Buttons use 34px controls, 2px gaps, 7px between menu rows at 100% scale.
            var pen = At(414, 490);
            Point swatch(int n) => new(pen.X - 36 + n * 27, pen.Y + 50);
            await Click(swatch(1));
            // Real mice can produce several positions before the window gets
            // its next move. The upper edge must still be drawn at full speed.
            Point[] sweep =
            [
                At(106, 182),
                At(108, 135),
                At(127, 106),
                At(158, 106),
                At(208, 106),
                At(241, 106),
                At(270, 106),
                At(305, 106),
                At(332, 119),
                At(345, 155),
                At(346, 217)
            ];
            // Starting a second stroke at the same origin within the OS
            // double-click interval must not confirm the screenshot.
            for (var index = 0; index < 2; index++)
            {
                lab.Pointer(overlay, sweep[0], sweep[^1], Input.Mouse(2));
                try
                {
                    await Task.Delay(75);
                    InApp();
                    var fast = sweep.Skip(1).Select(v => Input.Move(v, lab.pattern.Desktop, coalesce: true)).ToArray();
                    Require(SendInput((uint)fast.Length, fast, Marshal.SizeOf<Input>()) == fast.Length, "快速画线失败");
                    lab.lastPointer = sweep[^1];
                }
                finally
                {
                    Input[] release = [Input.Mouse(4)];
                    Require(SendInput(1, release, Marshal.SizeOf<Input>()) == 1, "释放画笔失败");
                }
                await Task.Delay(180);
                VerifyInk(200, 106, 0xf86c6c);
                VerifyInk(345, 171, 0xf86c6c);
                Require(lab.clipboard.Unchanged, "重复起笔不应完成截图");
            }
            await Key(Keys.LControlKey, Keys.Z);
            VerifyInk(345, 171, 0xf86c6c);
            Preview("02-fast-stroke");
            await Key(Keys.LControlKey, Keys.Z);
            Console.WriteLine("PASS 快速转弯保留收笔处的轨迹，从同一点连续画两笔不误触双击复制");
            var detour = At(235, 206);
            await Hold(At(120, 115), At(350, 115), 2250, () =>
            {
                Input[] move = [Input.Move(detour, lab.pattern.Desktop)];
                Require(SendInput(1, move, Marshal.SizeOf<Input>()) == 1, "模拟拉直时鼠标移动中断");
                lab.lastPointer = detour;
            });
            VerifyInk(235, 115, 0xf86c6c);
            await Key(Keys.LControlKey, Keys.Z);
            Console.WriteLine("PASS 画笔按住一秒后仅保留起点和终点，中途移动不会使直线弯曲");
            await Drag(At(105, 105), At(209, 105), At(296, 105));
            await Click(swatch(3));
            await Drag(At(105, 139), At(204, 139), At(296, 139));
            Preview("03-two-colors");
            VerifyInk(172, 105, 0xf86c6c);
            VerifyInk(172, 139, 0xf8d45f);
            await Key(Keys.LControlKey, Keys.Z);
            VerifyInk(172, 105, 0xf86c6c);
            await Key(Keys.LControlKey, Keys.Y);
            VerifyInk(172, 139, 0xf8d45f);
            Console.WriteLine("PASS 新笔换色不改旧笔，撤销和重做保留每一笔原色");
        }

        private async Task CheckComposition()
        {
            await Click(At(142, 195));
            foreach (var key in new[] { Keys.N, Keys.I, Keys.H, Keys.A, Keys.O }) await Key(key);
            var direct = string.Equals(CurrentText(), "nihao", StringComparison.OrdinalIgnoreCase);
            await Key(Keys.Escape);
            if (CurrentText() is null)
            {
                Require(direct, "候选词还没确认，Esc 已退出文本框");
                await Key(Keys.LControlKey, Keys.Z);
                Console.WriteLine("PASS 字母进入文本框，未触发工具切换。当前为直接输入，未测候选词");
            }
            else
            {
                Require(CurrentText() == "", "Esc 应只清除输入法当前组合");
                foreach (var key in new[] { Keys.N, Keys.I, Keys.H, Keys.A, Keys.O, Keys.Space }) await Key(key);
                Require(CurrentText()?.Any(c => c > 127) == true, "候选文字未进入文本框");
                var committed = CurrentText();
                foreach (var key in new[] { Keys.Z, Keys.H, Keys.O, Keys.N, Keys.G, Keys.Enter }) await Key(key);
                Require(CurrentText() is { } result && result.StartsWith(committed!) && !result.Contains('\n'),
                    "输入法中的回车没有只确认候选内容");
                await Key(Keys.Escape);
                Require(CurrentText() is null, "候选词确认后 Esc 未结束文字编辑");
                await Key(Keys.LControlKey, Keys.Z);
                Console.WriteLine("PASS 中文输入法的取消、空格选字和回车确认均保留截图");
            }
        }

        private async Task CheckOverflow()
        {
            var overflowAt = At(462, 210);
            var tinyCorner = At(496, 228);
            const string longNote = "测试一段必须保留的口述，请把右边的按钮左移十六像素，不要改变它的宽度和颜色。";
            await Drag(overflowAt, tinyCorner);
            await Text(longNote);
            Require(CurrentText() == longNote, "小文本框丢弃了部分原文");
            await Key(Keys.Escape);
            await Key(Keys.Escape);
            Require(CurrentText() == null, "过满文本框正在阻止退出文字编辑");
            await Key(Keys.LControlKey, Keys.Y);
            Require(CurrentText() == longNote, "恢复小框时丢失原文");
            await Key(Keys.Escape);
            await Drag(tinyCorner, At(885, 350));
            Require(CurrentText() == null, "结束编辑后放大框体，文字应自动排入框内");
            await Click(At(530, 237));
            Require(CurrentText() == longNote, "扩大文本框后原文不完整");
            await Key(Keys.Escape);
            await Key(Keys.LControlKey, Keys.Z);
            Console.WriteLine("PASS 超出最小字号容量时可退出、恢复和拉大文本框，完整保留原文");
        }

        private async Task CheckTextHistory()
        {
            await Click(At(400, 75));
            await Text("撤销测试");
            await Key(Keys.LControlKey, Keys.Z);
            Require(CurrentText() == "", "首次撤销应保留空文本框");
            await Key(Keys.LControlKey, Keys.Z);
            Require(CurrentText() == null, "连续撤销没有退回画布");
            await Key(Keys.LControlKey, Keys.Z);
            VerifyInk(172, 105, 0xf86c6c);
            await Key(Keys.LControlKey, Keys.Y);
            VerifyInk(172, 139, 0xf8d45f);
            await Key(Keys.LControlKey, Keys.Y);
            Require(CurrentText() == "", "重做没有恢复文本框");
            await Key(Keys.LControlKey, Keys.Y);
            Require(CurrentText() == "撤销测试", "重做没有找回撤销的文字");
            await Key(Keys.LControlKey, Keys.Z);
            Console.WriteLine("PASS Ctrl+Z 从输入文字、空框连续退到画布，Ctrl+Y 逐步恢复");
        }

        private async Task CheckTyping()
        {
            await Text("按钮向左移动 16 px");
            await Key(Keys.Enter);
            await Text("字号保持不变");
            Require(CurrentText() == "按钮向左移动 16 px\r\n字号保持不变", "回车没有在同一个编辑框换行");
            await Click(At(504, 97), true);
            await Key(Keys.Escape);
            Require(CurrentText() == "按钮向左移动 16 px\r\n字号保持不变", "关闭右键菜单不能连带结束文字编辑");
            await Click(At(701, 540));
            await Key(Keys.Escape);
            Require(CurrentText() == "按钮向左移动 16 px\r\n字号保持不变", "退出吸管不能连带结束文字编辑");
            Preview("04-manual-text");
            await Key(Keys.Escape);
            Require(CurrentText() == null, "Esc 没有结束文字编辑");
            InApp();
            await Click(At(525, 96));
            Require(CurrentText() == "按钮向左移动 16 px\r\n字号保持不变", "文字工具点击已有文字未进入原位编辑");
            await Key(Keys.LControlKey, Keys.A);
            await Text("第二次输入");
            Require(CurrentText() == "第二次输入", "文字没有选中并替换");
            await Key(Keys.LControlKey, Keys.Z);
            Require(CurrentText() == "按钮向左移动 16 px\r\n字号保持不变", "输入框内撤销未保留原文");
            await Key(Keys.LControlKey, Keys.Enter);
            Require(CurrentText() == null, "Ctrl+Enter 应仅结束文本编辑");
            await Drag(At(425, 190), At(825, 299));
            await Text("请将这行标题向左移动 16 像素，英文和数字保持同一行。");
            Preview("05-fit-text");
            await Key(Keys.Escape);
            InApp();
            Console.WriteLine("PASS 真正编辑窗口内输入中英文，回车换行，Esc 只结束文字");
        }

        private async Task CheckNumberText()
        {
            await Key(Keys.N);
            await Click(At(522, 490), true);
            await Key(Keys.Down);
            await Key(Keys.Enter);
            var badge = At(665, 345);
            var edge = At(665, 356);
            var original = lab.pattern.Image.GetPixel(edge.X - lab.pattern.Desktop.X, edge.Y - lab.pattern.Desktop.Y).ToArgb() & 0xffffff;
            await Click(badge);
            Require(CurrentText() == "", "序号文字工具没有立即进入输入状态");
            await Text("缩小 4 像素");
            Require(CurrentText() == "缩小 4 像素", "序号旁的文字不可编辑");
            VerifyInk(665, 356, 0xc4f678);
            Preview("05-number-text");
            await Key(Keys.Escape);
            await Key(Keys.LControlKey, Keys.Z);
            VerifyInk(665, 356, original);
            await Key(Keys.LControlKey, Keys.Y);
            VerifyInk(665, 356, 0xc4f678);
            await Key(Keys.E);
            await Click(badge);
            VerifyInk(665, 356, original);
            await Key(Keys.LControlKey, Keys.Z);
            VerifyInk(665, 356, 0xc4f678);
            await Key(Keys.LControlKey, Keys.Z);
            VerifyInk(665, 356, original);
            Console.WriteLine("PASS 序号文字立即编辑，标记和说明可以整组撤销、重做和擦除");
        }

        private async Task CheckCircleAndExport()
        {
            var pen = At(414, 490);
            await Key(Keys.P);
            await Click(pen, true);
            Preview("06-tool-menu");
            await Key(Keys.Escape);
            await Hold(pen, new Point(pen.X + 68, pen.Y + 134), 580);
            await Drag(At(132, 210), At(240, 185), At(300, 219), At(282, 298), At(182, 312), At(110, 278));
            await Text("移到左侧");
            Require(CurrentText() == "移到左侧", "圈注后未直接进入编辑，或文字未进入当前标签");
            Console.WriteLine("PASS 右键展开，长按后直接滑动到圈注工具，松手选择并原位输入");
            Preview("07-circle-note");
            await Key(Keys.Escape);
            InApp();
            await Key(Keys.V);
            Preview("08-guides");
            await Key(Keys.LControlKey, Keys.S);
            var exports = ExportFolder;
            await Until(() => Directory.Exists(exports) && Directory.EnumerateFiles(exports, "*.png").Any(), "没有保存 PNG");
            await Until(() => WindowFromPoint(target) == lab.Handle, "保存完未关闭截图");
            using var saved = new Bitmap(Directory.EnumerateFiles(exports, "*.png").OrderByDescending(File.GetLastWriteTimeUtc).First());
            Require(saved.Size == area.Size, "保存尺寸不正确");
            Require((saved.GetPixel(172, 105).ToArgb() & 0xffffff) == 0xf86c6c, "保存后的红色标注改变");
            Require((saved.GetPixel(172, 139).ToArgb() & 0xffffff) == 0xf8d45f, "保存后的黄色标注改变");
            Require(lab.clipboard.Unchanged, "仅保存图片时剪贴板被意外写入");
            saved.Save(Path.Combine(labDir, "09-export.png"), ImageFormat.Png);
            Console.WriteLine("PASS 保存原尺寸带标注 PNG，不修改剪贴板");
        }

    }
}
