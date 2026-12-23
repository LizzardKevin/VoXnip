using static VoXnip.Check.Native;

namespace VoXnip.Check;

internal sealed partial class Lab
{
    // Requires the two reviewed reader packages in an isolated acceptance profile.
    async Task CheckReaders(Rectangle screen)
    {
        Require(DeviceDpi == 96 && screen.Width >= 1300 && screen.Height >= 830,
            "识别测试需要至少 1300 × 830、缩放 100% 的主屏");
        var area = new Rectangle(screen.Left + (screen.Width - 940) / 2, screen.Top + (screen.Height - 760) / 2, 940, 460);
        var labDir = Path.Combine(Path.GetDirectoryName(exe)!, "previews");
        Directory.CreateDirectory(labDir);
        foreach (var mode in suite == "--vision" ? new[] { "vision" } : new[] { "word", "all", "qr" })
        {
            using (var g = Graphics.FromImage(pattern.Image))
            {
                g.TranslateTransform(area.X - pattern.Desktop.X, area.Y - pattern.Desktop.Y);
                g.FillRectangle(Brushes.White, 0, 0, area.Width, area.Height);
                if (mode == "vision")
                {
                    g.FillRectangle(Brushes.Red, 0, 0, area.Width / 2, area.Height);
                    g.FillRectangle(Brushes.Lime, area.Width / 2, 0, area.Width / 2, area.Height);
                }
                else if (mode == "qr") DrawQr(g);
                else
                {
                    using var font = new Font("Consolas", 60, GraphicsUnit.Pixel);
                    g.DrawString("Windows 2026", font, Brushes.Black, 90, 138);
                }
            }
            Refresh();
            await Task.Delay(200);
            var scene = Rectangle.Inflate(area, 12, 12);
            scene.Height += 230;
            Require(pattern.Visible(scene), "自测画面被覆盖");
            using var request = StartApp("--capture");
            await Until(() => request.HasExited && IsOverlay(WindowFromPoint(area.Location)), "无法进入截图");
            var overlay = WindowFromPoint(area.Location);
            await Task.Delay(180);
            var editor = new Editor(this, overlay, area, scene, labDir);
            await editor.SelectArea();
            if (mode == "vision")
            {
                await editor.Describe();
                await Until(() => !IsOverlay(overlay) && !clipboard.Unchanged, "看图未结束");
                await clipboard.VerifyVision();
                Console.WriteLine("PASS 本机视觉分析、确认、复制及退出");
                return;
            }
            await editor.ReadTextOrQr(mode);
            await Until(() => !IsOverlay(overlay) && !clipboard.Unchanged, "复制文字后截图未结束");
            await clipboard.VerifyText(mode switch { "qr" => "VOXNIP-QR-2026", "word" => "2026", _ => "Windows 2026" });
            Console.WriteLine($"PASS {mode} 原生菜单识别、仅复制预期文字、退出截图");
        }
    }

    // Known 21×21 QR payload VOXNIP-QR-2026. Put the symbol against the crop edges.
    static void DrawQr(Graphics g)
    {
        int[] rows = [0x1fd37f, 0x105241, 0x17555d, 0x17495d, 0x17475d, 0x104041, 0x1fd57f,
            0x600, 0x17254f, 0x18d62a, 0x433d3, 0xf10bc, 0x1588da, 0x1f4300, 0x847f,
            0x1ada41, 0x19ca5d, 0x8a75d, 0x4095d, 0x55f41, 0xe397f];
        for (int y = 0; y < rows.Length; y++)
            for (int x = 0; x < rows.Length; x++)
                if ((rows[y] & (1 << x)) != 0) g.FillRectangle(Brushes.Black, 8 * x, 8 * y, 8, 8);
    }

    sealed partial class Editor
    {
        [System.Runtime.InteropServices.DllImport("user32.dll")]
        static extern bool PostMessageW(nint owner, uint message, nuint wp, nint lp);

        public async Task Describe()
        {
            foreach (var action in new nuint[] { 7, 6 })
            {
                await Click(At(234,490));
                Preview("vision-menu");
                await Click(At(260,644));
                await Until(() => lab.OwnWindow(GetForegroundWindow(), "#32770") &&
                    GetWindow(GetForegroundWindow(), 4) == overlay, "未出现当前选区的分析确认");
                var modal = GetForegroundWindow();
                Require(lab.OwnWindow(modal, "#32770") && PostMessageW(modal, 0x111, action, 0), "确认弹窗不匹配");
                await Until(() => GetForegroundWindow() == overlay, "未回到截图窗口");
                await Task.Delay(240);
                Require(lab.clipboard.Unchanged, "复制前不应改动剪贴板");
            }
            await Until(() => Processes("llama-server").Count > 0, "没有启动内置推理引擎", 65000);
            await Task.Delay(Environment.GetEnvironmentVariable("VOXNIP_TEST_CPU") == null ? 16500 : 30000);
            Preview("vision-result");
            await Key(Keys.LControlKey, Keys.C);
        }
        public async Task ReadTextOrQr(string mode)
        {
            await Click(At(234, 490));
            Preview("reader-menu");
            await Click(At(260, mode == "qr" ? 576 : 542));
            await Task.Delay(1500);
            Preview("reader-" + mode);
            Require(lab.clipboard.Unchanged, "尚未确认时不应写剪贴板");
            if (mode == "word")
            {
                await Drag(At(365, 174), At(511, 174));
                Preview("reader-selected");
                await Click(At(887, 490));
            }
            else
            {
                if (mode == "all") await Key(Keys.LControlKey, Keys.A);
                await Key(Keys.LControlKey, Keys.C);
            }
        }
    }
}
