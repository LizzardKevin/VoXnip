using static VoXnip.Check.Native;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;

namespace VoXnip.Check;

internal sealed partial class Lab
{
    // Only the synthetic, fully occluded test desktop is eligible for these checks.
    // No window titles, user inputs or pixels from the real desktop are recorded.
    async Task CheckEditor(Rectangle screen)
    {
        Require(DeviceDpi == 96 && screen.Width >= 1300 && screen.Height >= 830,
            "本组像素基准需要至少 1300 × 830、缩放 100% 的主屏");
        var area = new Rectangle(screen.Left + (screen.Width - 940) / 2, screen.Top + (screen.Height - 760) / 2, 940, 460);

        var labDir = Path.Combine(Path.GetDirectoryName(exe)!, "previews");
        Directory.CreateDirectory(labDir);
        var sample = Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, "../../../../..", "prototype", "alps.png"));
        if (File.Exists(sample))
        {
            using var image = Image.FromFile(sample);
            using var g = Graphics.FromImage(pattern.Image);
            var width = Math.Max(pattern.Image.Width, pattern.Image.Height * image.Width / image.Height);
            var height = width * image.Height / image.Width;
            g.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.HighQualityBicubic;
            g.DrawImage(image, (pattern.Image.Width - width) / 2, (pattern.Image.Height - height) / 2, width, height);
        }
        Refresh();
        await Task.Delay(220);
        var scene = new Rectangle(area.X - 64, area.Y - 65, area.Width + 128, Math.Min(area.Height + 394, screen.Bottom - area.Y + 65));
        Require(pattern.Visible(scene), "编辑测试的底图没有完全遮住画布");
        using var snapButton = new Button
        {
            Text = "VoXnip",
            Bounds = new Rectangle(
            area.Left + 121 - pattern.Desktop.Left, area.Top + 85 - pattern.Desktop.Top, 342, 91)
        };
        if (suite == "--snap")
        {
            Controls.Add(snapButton);
            Refresh();
            await Task.Delay(140);
        }
        if (suite == "--compact")
        {
            using var request = StartApp("--capture");
            await Until(() => request.HasExited, "未收到截图请求");
        }
        else Press(Handle, Keys.LWin, Keys.LShiftKey, Keys.S);
        var target = area.Location;
        await Until(() => IsOverlay(WindowFromPoint(target)), "无法激活选区");
        var overlay = WindowFromPoint(target);
        await Task.Delay(170);
        var editor = new Editor(this, overlay, area, scene, labDir);
        switch (suite)
        {
            case "--snap": await editor.CheckSnap(snapButton); return;
            case "--color": await editor.CheckColor(); return;
            case "--history": await editor.CheckKeyboardSelection(); break;
        }
        await editor.SelectArea();
        switch (suite)
        {
            case "--compact": await editor.CheckCompact(); break;
            case "--history": await editor.CheckHistory(); break;
            case "--shapes": await editor.CheckShapes(); break;
            case "--pin": await editor.CheckPin(); break;
            case "--voice": await editor.CheckVoice(); break;
            case "--ink": await editor.CheckHandwriting(); break;
            case "--editor": await editor.CheckAnnotation(); break;
            default: throw new Failure("未知的编辑器验收项目");
        }
    }

    sealed partial class Editor(Lab lab, nint overlay, Rectangle area, Rectangle scene, string labDir)
    {
        Point target => area.Location;
        string ExportFolder => Path.Combine(Path.GetTempPath(), $"VoXnip-check-{lab.app!.Id}", "export");
        Point At(int x, int y) => new(area.Left + x, area.Top + y);
        public async Task SelectArea()
        {
            await Drag(area.Location, new Point(area.Right, area.Bottom));
            Preview("01-selection");
        }
        void InApp(bool initialSelection = false)
        {
            lab.CheckProcess();
            var foreground = GetForegroundWindow();
            Require(lab.IsOverlay(overlay) && (foreground == overlay || initialSelection && foreground == lab.Handle)
                && WindowFromPoint(target) == overlay,
                $"焦点离开原生截图编辑器，已停止测试。测试窗前台 {foreground == lab.Handle}，截图层前台 {foreground == overlay}，画布可见 {WindowFromPoint(target) == overlay}");
        }
        Bitmap Read(Rectangle r)
        {
            InApp();
            foreach (var p in new[] { r.Location, new Point(r.Right - 1, r.Top), new Point(r.Left, r.Bottom - 1), new Point(r.Right - 1, r.Bottom - 1) })
                Require(WindowFromPoint(p) == overlay, "测试画面被其他窗口覆盖");
            var result = new Bitmap(r.Width, r.Height, PixelFormat.Format32bppRgb);
            using var g = Graphics.FromImage(result);
            g.CopyFromScreen(r.Location, Point.Empty, r.Size);
            return result;
        }
        void Preview(string name)
        {
            using var pixels = Read(scene);
            pixels.Save(Path.Combine(labDir, name + ".png"), ImageFormat.Png);
        }
        void VerifyInk(int x, int y, int expected)
        {
            using var sample = Read(new Rectangle(At(x, y), new Size(1, 1)));
            int rgb = sample.GetPixel(0, 0).ToArgb() & 0xffffff;
            Require(rgb == expected, $"第 {x},{y} 像素颜色应为 {expected:X6}，实际为 {rgb:X6}");
        }
        async Task Click(Point p, bool right = false)
        {
            InApp();
            lab.Pointer(overlay, p, p, Input.Mouse(right ? 8u : 2u), Input.Mouse(right ? 16u : 4u));
            await Task.Delay(125);
        }
        async Task Drag(Point start, params Point[] ends)
        {
            InApp(start == area.Location);
            var sequence = ends.Select(v => Input.Move(v, lab.pattern.Desktop)).ToArray();
            lab.Pointer(overlay, start, ends[^1], [Input.Mouse(2), .. sequence, Input.Mouse(4)]);
            await Task.Delay(140);
        }
        async Task Key(params Keys[] chord)
        {
            InApp();
            lab.Press(overlay, chord);
            await Task.Delay(120);
        }
        async Task Text(string value)
        {
            InApp();
            lab.Send(overlay, [.. value.SelectMany(c => new[] { Input.Unicode(c, false), Input.Unicode(c, true) })]);
            await Task.Delay(200);
        }
        string? CurrentText()
        {
            InApp();
            var field = FindWindowEx(overlay, 0, "Edit", null);
            if (field == 0) return null;
            var data = new StringBuilder(4096);
            Require(ReadText(field, 0xd, 4096, data, 2, 400, out _) != 0, "无法读取受控测试文本");
            return data.ToString();
        }
        async Task Hold(Point start, Point end, int ms, Action? observe = null)
        {
            InApp();
            lab.Pointer(overlay, start, start, Input.Mouse(2));
            try
            {
                await Task.Delay(ms / 2);
                if (observe != null)
                {
                    InApp();
                    observe();
                }
                await Task.Delay(ms - ms / 2);
                InApp();
                if (start != end)
                {
                    Input[] move = [Input.Move(end, lab.pattern.Desktop)];
                    Require(SendInput(1, move, Marshal.SizeOf<Input>()) == 1, "拖动中断");
                    lab.lastPointer = end;
                }
            }
            finally
            {
                Input[] up = [Input.Mouse(4)];
                Require(SendInput(1, up, Marshal.SizeOf<Input>()) == 1, "鼠标释放失败");
            }
            await Task.Delay(180);
        }
    }
}
