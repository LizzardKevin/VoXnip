using static VoXnip.Check.Native;
using System.Runtime.InteropServices;

namespace VoXnip.Check;

internal sealed partial class Lab
{
    sealed partial class Editor
    {
        public async Task CheckSnap(Button snapButton)
        {
            var middle = At(235, 111);
            for (var attempt = 0; attempt < 6; attempt++)
            {
                lab.Pointer(overlay, middle, middle, Input.Key(Keys.LMenu, false));
                try
                {
                    await Task.Delay(340);
                    InApp(true);
                    Require(WindowFromPoint(middle) == overlay, "吸附时画布失去焦点");
                    Input[] click = [Input.Mouse(2), Input.Mouse(4)];
                    Require(SendInput(2, click, Marshal.SizeOf<Input>()) == 2, "吸附点击失败");
                    if (attempt % 2 != 0) await Task.Delay(100);
                }
                finally
                {
                    Input[] release = [Input.Key(Keys.LMenu, true)];
                    Require(SendInput(1, release, Marshal.SizeOf<Input>()) == 1, "未能释放 Alt");
                }
                await Task.Delay(180);
                VerifyInk(180, 84, 0xc4f678);
                VerifyInk(180, 176, 0xc4f678);
                if (attempt < 5) await Key(Keys.LControlKey, Keys.Z);
            }
            Preview("snap-01-button");
            await Key(Keys.LControlKey, Keys.S);
            var folder = ExportFolder;
            await Until(() => Directory.Exists(folder) && Directory.EnumerateFiles(folder, "*.png").Any(), "吸附后未保存");
            using var frame = new Bitmap(Directory.EnumerateFiles(folder, "*.png").OrderByDescending(File.GetLastWriteTimeUtc).First());
            Require(frame.Size == snapButton.Size, $"控件应为 {snapButton.Size}，实际吸附 {frame.Size}");
            lab.Controls.Remove(snapButton);
            Console.WriteLine("PASS 连续六次交替快速与正常松开 Alt，吸附后保存尺寸为 342 × 91 像素");
        }

        public async Task CheckColor()
        {
            Require(lab.clipboard.CanCopy, "剪贴板无法无损备份");
            var pick = At(232, 214);
            lab.Pointer(overlay, pick, pick);
            await Task.Delay(160);
            InApp(true);
            lab.Press(overlay, Keys.C);
            await Until(() => !lab.clipboard.Unchanged, "没有复制色值");
            var expected = lab.pattern.Image.GetPixel(pick.X - lab.pattern.Desktop.X, pick.Y - lab.pattern.Desktop.Y).ToArgb() & 0xffffff;
            await lab.clipboard.VerifyText($"#{expected:X6}");
            Console.WriteLine("PASS 放大镜取色来自未压暗的原始像素，未触发图片粘贴");
        }

        public async Task CheckKeyboardSelection()
        {
            var sampleRect = new Rectangle(At(650, 195), new Size(74, 48));
            lab.Pointer(overlay, At(80, 105), At(80, 105));
            await Task.Delay(140);
            Require(!lab.pattern.Visible(sampleRect), "开始框选前应有压暗蒙层");
            async Task Observe(Keys command, bool selected)
            {
                InApp(true);
                lab.Press(overlay, Keys.LControlKey, command);
                await Task.Delay(200);
                Require(lab.pattern.Visible(sampleRect) == selected,
                    $"首次点击前 Ctrl+{command} 没有在截图内生效，焦点在画布 {GetForegroundWindow() == overlay}");
            }
            await Observe(Keys.A, true);
            await Observe(Keys.Z, false);
            await Observe(Keys.Y, true);
            await Observe(Keys.Z, false);
            Console.WriteLine("PASS 不动鼠标就能全选、撤销、重做，不把指令交给下方窗口");
        }

        public async Task CheckHistory()
        {
            await Key(Keys.N);
            Point Center(int i) => At(70 + i % 5 * 125, 60 + i / 5 * 80);
            for (var n = 0; n < 25; n++) await Click(Center(n));
            Preview("history-25");
            for (var n = 0; n < 21; n++) await Key(Keys.LControlKey, Keys.Z);
            Preview("history-05");
            for (var n = 0; n < 25; n++)
            {
                var p = Center(n); p.Offset(0, 11);
                var color = n < 5 ? 0xc4f678 : lab.pattern.Image.GetPixel(p.X - lab.pattern.Desktop.Left, p.Y - lab.pattern.Desktop.Top).ToArgb() & 0xffffff;
                VerifyInk(p.X - area.X, p.Y - area.Y, color);
            }
            for (var n = 0; n < 20; n++) await Key(Keys.LControlKey, Keys.Y);
            VerifyInk(70 + 4 * 125, 60 + 4 * 80 + 11, 0xc4f678);
            await Key(Keys.Escape);
            await Until(() => !lab.IsOverlay(overlay), "连续撤销后退出失败");
            Console.WriteLine("PASS 画 25 个序号，撤销 21 次仍保留前 5 个，重做 20 次全部恢复");
        }

    }
}
