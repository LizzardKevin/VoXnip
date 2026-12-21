using System.Runtime.InteropServices;
using System.Diagnostics;
using VoXnip;

namespace Probe;

internal sealed class Lab : Form
{
    [DllImport("user32.dll")] static extern bool RegisterHotKey(nint h, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] static extern bool UnregisterHotKey(nint h, int id);
    [DllImport("user32.dll")] static extern nint GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(nint hwnd);
    [DllImport("user32.dll")] static extern uint SendInput(uint count, Stroke[] strokes, int size);
    [StructLayout(LayoutKind.Explicit, Size = 40)]
    struct Stroke
    {
        [FieldOffset(0)] public int type;
        [FieldOffset(8)] public ushort key;
        [FieldOffset(12)] public int flags;
    }
    public Lab()
    {
        Text = "VoXnip · 快捷键测试";
        StartPosition = FormStartPosition.CenterScreen;
        Size = new Size(640, 360);
        ShowInTaskbar = true;
    }

    private readonly List<Chord> seen = new();
    private int original;
    private static void Assert(bool success, string message)
    {
        if (!success) throw new InvalidOperationException(message);
        Console.WriteLine("PASS " + message);
    }
    protected override void WndProc(ref Message m)
    {
        if (m.Msg == 0x312) original++;
        base.WndProc(ref m);
    }

    private void Press(params Keys[] keys) => PressTo(Handle, keys);
    private void PressTo(nint expected, params Keys[] keys)
    {
        if (GetForegroundWindow() != expected || new[] { Keys.Menu, Keys.ControlKey, Keys.ShiftKey, Keys.LWin, Keys.RWin }.Any(Shortcuts.Down))
            throw new InvalidOperationException($"焦点或修饰键已变化，停止测试 {GetForegroundWindow()} {Handle}, alt {Shortcuts.Down(Keys.Menu)} ctrl {Shortcuts.Down(Keys.ControlKey)} shift {Shortcuts.Down(Keys.ShiftKey)} win {Shortcuts.Down(Keys.LWin)}");
        var batch = keys.Select(k => new Stroke { type = 1, key = (ushort)k })
            .Concat(keys.Reverse().Select(k => new Stroke { type = 1, key = (ushort)k, flags = 2 })).ToArray();
        if (SendInput((uint)batch.Length, batch, 40) != batch.Length) throw new Exception("输入事件没有送达");
    }
    static string NativeTools() => string.Join(",", new[] { "SnippingTool", "ScreenClippingHost", "ScreenSketch" }
        .SelectMany(n => Process.GetProcessesByName(n)).Select(p => p.Id).Order());
    async Task FocusLab()
    {
        SetForegroundWindow(Handle);
        await Task.Delay(230);
        if (GetForegroundWindow() != Handle)
        {
            TopMost = true;
            await Task.Delay(150);
            var old = Cursor.Position;
            var pt = PointToScreen(new Point(120, 80));
            if (WindowFromPoint(pt) != Handle) throw new Exception("测试窗口被遮挡");
            Cursor.Position = pt;
            if (WindowFromPoint(Cursor.Position) == Handle) mouse_event(6, 0, 0, 0, 0);
            Cursor.Position = old;
            TopMost = false;
            await Task.Delay(160);
        }
    }

    async Task Coexist()
    {
        await FocusLab();
        var app = Process.GetProcessesByName("VoXnip.Probe").Single();
        var before = GetClipboardSequenceNumber();
        foreach (var key in new[] { Keys.S, Keys.A })
        {
            var point = PointToScreen(new Point(120, 80));
            Assert(WindowFromPoint(point) == Handle, "测试区域属于空白窗口");
            Press(Keys.LMenu, key);
            Assert(await Until(() =>
            {
                GetWindowThreadProcessId(WindowFromPoint(point), out var pid);
                return pid == app.Id;
            }), "同开时 Alt+" + key + " 唤起 VoXnip");
            await Task.Delay(200);
            var fg = GetForegroundWindow();
            GetWindowThreadProcessId(fg, out var owner);
            if (fg != Handle && owner != app.Id) throw new Exception("其他程序获得焦点");
            PressTo(fg, Keys.Escape);
            Assert(await Until(() => WindowFromPoint(point) == Handle && GetForegroundWindow() == Handle), "已取消，返回原窗口");
        }
        Assert(before == GetClipboardSequenceNumber(), "未改剪贴板");
    }
    async Task KeysTest()
    {
        await FocusLab();
        var native = NativeTools();
        Assert(RegisterHotKey(Handle, 1, 1, 83), "Alt+S 已被测试窗口预先注册");
        try
        {
            using (var listener = new Shortcuts((ch, hwnd) => BeginInvoke(() => seen.Add(ch))))
            {
                Assert(RegisterHotKey(Handle, 2, 1, 65), "监听启动后另一个窗口仍可注册 Alt+A");
                foreach (var (ch, keys) in new[]{
                    (Chord.AltS,new[]{Keys.LMenu,Keys.S}), (Chord.AltA,new[]{Keys.LMenu,Keys.A}),
                    (Chord.WinShiftS,new[]{Keys.LWin,Keys.LShiftKey,Keys.S}),
                    (Chord.PrintScreen,new[]{Keys.PrintScreen})})
                {
                    seen.Clear();
                    Press(keys);
                    await Task.Delay(450);
                    Console.WriteLine($"Observed {string.Join(',', seen)} native={NativeTools()} owner={original} foreground={GetForegroundWindow() == Handle}");
                    Assert(seen.SequenceEqual(new[] { ch }) && original == 0 && GetForegroundWindow() == Handle, ch + " 单次命中，原处理程序没有收到事件");
                }
                await Task.Delay(450);
                Assert(native == NativeTools(), "没有新系统截图进程");
                Assert(Shortcuts.Match(Keys.PrintScreen, true, false, false, false) == null &&
                    Shortcuts.Match(Keys.PrintScreen, false, true, false, false) == null &&
                    Shortcuts.Match(Keys.S, false, false, false, true) == null, "保留 Alt+PrtSc、Win+PrtSc、Ctrl+S");
            }
            Press(Keys.LMenu, Keys.S);
            await Task.Delay(180);
            Assert(original == 1, "退出后 Alt+S 立即恢复");
        }
        finally
        {
            UnregisterHotKey(Handle, 1);
            UnregisterHotKey(Handle, 2);
        }
    }
    [DllImport("user32.dll")] static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll")] static extern nint SendMessageW(nint h, int msg, nint w, nint l);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(nint hwnd, out uint pid);
    [DllImport("user32.dll")] static extern nint WindowFromPoint(Point pt);
    delegate bool Visit(nint w, nint l);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(nint h, Visit visit, nint l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(nint h, System.Text.StringBuilder s, int max);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern nint SendMessageW(nint h, int msg, nint w, string s);
    [DllImport("user32.dll")] static extern void mouse_event(uint flags, uint x, uint y, uint data, nint extra);

    static void Drag(nint canvas, Point start, Point end)
    {
        static nint Coords(Point p) => p.X | (p.Y << 16);
        SendMessageW(canvas, 0x201, 1, Coords(start));
        SendMessageW(canvas, 0x200, 1, Coords(end));
        SendMessageW(canvas, 0x202, 0, Coords(end));
    }
    static async Task<bool> Until(Func<bool> predicate)
    {
        for (int i = 0; i < 60; ++i) { if (predicate()) return true; await Task.Delay(50); }
        return false;
    }
    async Task External(RichTextBox box, TextBox plain)
    {
        var start = new ProcessStartInfo(Environment.GetEnvironmentVariable("VOXNIP_EXE") ?? Path.Combine(AppContext.BaseDirectory, "VoXnip.Probe.exe")) { UseShellExecute = false };
        Assert(RegisterHotKey(Handle, 1, 1, 83), "外部应用已经占用 Alt+S");
        using var peer = Process.Start(start)!;
        try
        {
            Assert(await Until(() => { peer.Refresh(); return peer.MainWindowHandle != 0; }), "另一个进程启动截图工具");
            var main = peer.MainWindowHandle;
            await Task.Delay(260);
            Assert(RegisterHotKey(Handle, 2, 1, 65), "截图工具运行时外部应用能注册 Alt+A");
            var native = NativeTools();
            var old = original;
            foreach (var action in new[] { "Alt+S", "Win+Shift+S", "PrintScreen", "Alt+A" })
            {
                bool copyOnly = action == "PrintScreen";
                box.Clear();
                Activate();
                var editor = copyOnly ? (Control)plain : box;
                editor.Focus();
                Assert(await Until(() => GetForegroundWindow() == Handle && editor.Focused), "原输入框处于前台");
                var p = box.PointToScreen(new Point(4, 4)) - new Size(SystemInformation.VirtualScreen.Location);
                var keys = action switch
                {
                    "Alt+S" => new[] { Keys.LMenu, Keys.S },
                    "Alt+A" => new[] { Keys.LMenu, Keys.A },
                    "PrintScreen" => new[] { Keys.PrintScreen },
                    _ => new[] { Keys.LWin, Keys.LShiftKey, Keys.S }
                };
                var before = GetClipboardSequenceNumber();
                Press(keys);
                var point = p + new Size(SystemInformation.VirtualScreen.Location);
                Assert(await Until(() =>
                {
                    var h = WindowFromPoint(point);
                    GetWindowThreadProcessId(h, out var pid);
                    return h != main && peer.Id == pid;
                }), action + " 唤起独立截图进程");
                await Task.Delay(100);
                var overlay = WindowFromPoint(point);
                GetWindowThreadProcessId(overlay, out var owner);
                Assert(owner == peer.Id && overlay != main, "画布归属正确");
                var restore = Cursor.Position;
                Cursor.Position = point;
                if (WindowFromPoint(Cursor.Position) != overlay) throw new Exception("画布已退出");
                mouse_event(2, 0, 0, 0, 0);
                await Task.Delay(80);
                Cursor.Position = point + new Size(100, 64);
                mouse_event(4, 0, 0, 0, 0);
                await Task.Delay(80);
                Cursor.Position = restore;
                Assert(GetForegroundWindow() == overlay, "拖动选区后画布已激活");
                Drag(overlay, p + new Size(10, 33), p + new Size(85, 33));
                if (action == "Win+Shift+S")
                {
                    nint field = 0;
                    EnumChildWindows(overlay, (w, _) =>
                    {
                        var cls = new System.Text.StringBuilder(256);
                        GetClassNameW(w, cls, 256);
                        if (cls.ToString().StartsWith("WindowsForms10.EDIT", StringComparison.OrdinalIgnoreCase)) field = w;
                        return field == 0;
                    }, 0);
                    Assert(field != 0 && SendMessageW(field, 12, 0, "调整红色箭头") != 0, "添加说明");
                }
                PressTo(overlay, Keys.Return);
                Assert(await Until(() => before != GetClipboardSequenceNumber() && Clipboard.ContainsImage()), "截图复制");
                await Task.Delay(320);
                Console.WriteLine($"external {action} foreground={GetForegroundWindow() == Handle} focus={editor.Focused} len={box.Rtf?.Length}");
                Assert(copyOnly ? (plain.Text == "" && box.TextLength == 0) : box.Rtf!.Length > 500, action + (copyOnly ? " 纯文本框只复制" : " 贴入外部富文本框"));
                if (action == "Win+Shift+S") Assert(box.Text.Contains("调整红色箭头") && box.Rtf!.Contains(@"\pict"), "外部窗口同时接收图片和文字");
                Assert(original == old && native == NativeTools(), "原快捷键和系统截图没有重复触发");
            }
            var stamp = GetClipboardSequenceNumber();
            Press(Keys.PrintScreen);
            await Task.Delay(350);
            var current = GetForegroundWindow();
            GetWindowThreadProcessId(current, out var activePid);
            if (current != Handle && activePid != peer.Id) throw new Exception("测试窗口已经切换");
            PressTo(current, Keys.Escape);
            await Task.Delay(220);
            Assert(GetForegroundWindow() == Handle && GetClipboardSequenceNumber() == stamp &&
                WindowFromPoint(box.PointToScreen(new Point(20, 20))) == box.Handle, "未框选时按 Esc 取消，不改剪贴板");
        }
        finally
        {
            UnregisterHotKey(Handle, 1);
            UnregisterHotKey(Handle, 2);
            if (!peer.HasExited)
            {
                peer.CloseMainWindow();
                if (!peer.WaitForExit(1200)) peer.Kill();
            }
        }
    }
    async Task EndToEnd(bool speech)
    {
        using var pad = new Workbench();
        pad.Show();
        pad.Activate();
        pad.Draft.Text = "验证草稿";
        pad.Draft.Select(pad.Draft.TextLength, 0);
        pad.Draft.Focus();
        Assert(await Until(() => GetForegroundWindow() == pad.Handle && pad.Draft.Focused), "验证窗口取得焦点");
        var start = pad.Draft.PointToScreen(new Point(3, 3)) - new Size(SystemInformation.VirtualScreen.Location);
        var original = pad.Draft.Text;
        await Task.Delay(220); PressTo(pad.Handle, Keys.LMenu, Keys.S);
        Assert(await Until(() => Application.OpenForms.OfType<VoXnip.Capture>().Any()), "Alt+S 唤起截图画布");
        var overlay = Application.OpenForms.OfType<VoXnip.Capture>().Single();
        Drag(overlay.Handle, start, start + new Size(180, 70));
        Drag(overlay.Handle, start + new Size(40, 40), start + new Size(145, 40));
        if (speech) await overlay.Import(Path.Combine(Speech.Root, ".local", "sample.wav"));
        if (Environment.GetEnvironmentVariable("VOXNIP_PREVIEW") == "1")
        {
            using var screen = new Bitmap(pad.Width, pad.Height);
            using (var g = Graphics.FromImage(screen)) g.CopyFromScreen(pad.Location, Point.Empty, pad.Size);
            screen.Save(Path.Combine(Speech.Root, ".local", "overlay.png"));
        }
        overlay.Finish();
        await Task.Delay(440);
        Console.WriteLine(pad.Status);
        Assert(pad.Draft.Text.StartsWith(original) && pad.Draft.Rtf!.Contains(@"\pict") &&
            (!speech || pad.Draft.Text.Contains("按钮改成蓝色")), "框选、标注、图文回填全流程");
        using var img = new Bitmap(Clipboard.GetImage()!);
        Assert(img.Size == new Size(180, 70) && img.GetPixel(110, 40).R > 200 && img.GetPixel(110, 40).G < 100, "标注确实写入截图像素");
        if (Environment.GetEnvironmentVariable("VOXNIP_PREVIEW") == "1")
        {
            using var screen = new Bitmap(pad.Width, pad.Height);
            using (var g = Graphics.FromImage(screen)) g.CopyFromScreen(pad.Location, Point.Empty, pad.Size);
            screen.Save(Path.Combine(Speech.Root, ".local", "draft.png"));
        }
        pad.Close();
    }
    async Task OutputTest(bool speech, bool external)
    {
        using var box = new RichTextBox { Dock = DockStyle.Fill, Text = "原有草稿" };
        using var plain = new TextBox { Dock = DockStyle.Bottom };
        Controls.AddRange([box, plain]);
        box.Focus();
        box.Select(box.TextLength, 0);
        var text = speech ? await Speech.Transcribe(Path.Combine(Speech.Root, ".local", "sample.wav"), default)
            : "请把图片右上角的按钮改成蓝色，再把下面的文字放大一点。";
        if (speech) Assert(text == "请把图片右上角的按钮改成蓝色，再把下面的文字放大一点。", "中文转写与样例相符");
        Console.WriteLine($"Focus={box.Focused} Fore={GetForegroundWindow() == Handle}"); var target = Target.Remember(Handle);
        Assert(target != null, "识别支持图片的输入框");
        var old = Clipboard.GetDataObject();
        if (old != null && old.GetFormats(false).Except(new[] { "System.String", "UnicodeText", "Text", "Locale", "OEMText" }).Any())
            throw new Exception("剪贴板有非文本内容，跳过系统剪贴板测试");
        var before = Clipboard.GetText();
        uint changed = 0;
        try
        {
            using var bmp = new Bitmap(160, 70);
            using (var g = Graphics.FromImage(bmp)) g.Clear(Color.Orange);
            changed = Target.Publish(bmp, text);
            Assert(Clipboard.ContainsImage() && Clipboard.ContainsText() && Clipboard.ContainsText(TextDataFormat.Rtf), "图片、文字、富文本均可读取");
            Assert(Clipboard.GetText(TextDataFormat.Html).Contains(text), "网页图文包含完整中文");
            Assert(await target!.Paste(changed, true), "原窗口接收图文");
            await Task.Delay(130);

            Assert(box.Text.StartsWith("原有草稿") && box.Text.EndsWith(text) &&
                (box.Rtf!.Contains(@"\pict") || box.Rtf.Contains(@"\object")), "图片和中文已插入且保留原草稿");
            plain.Focus();
            Assert(Target.Remember(Handle) == null && !await target.Paste(changed, true) && plain.Text == "", "焦点变化、纯文本框都不粘贴");
            box.Focus();
            box.Clear();
            changed = Target.Publish(bmp, "");
            Assert(await target.Paste(changed, false) && box.Rtf!.Length > 500, "单张图片可粘贴");
            box.ReadOnly = true;
            Assert(!await target.Paste(changed, false), "只读时不粘贴");
            box.ReadOnly = false;
            Assert(!await target.Paste(changed - 1, false), "剪贴板内容改变后停止粘贴");
            try { await EndToEnd(speech); if (external) await External(box, plain); }
            finally { if (Clipboard.ContainsImage()) { using var last = Clipboard.GetImage(); if (last?.Size is { Width: 180, Height: 70 } or { Width: 100, Height: 64 }) changed = GetClipboardSequenceNumber(); } }
        }
        finally
        {
            if (changed != 0 && GetClipboardSequenceNumber() == changed)
            {
                if (before.Length > 0) Clipboard.SetText(before); else Clipboard.Clear();
            }
        }
    }
    [STAThread]
    public static int Main(string[] args)
    {
        if (args.Contains("--unit"))
        {
            Assert(Shortcuts.Match(Keys.S, true, false, false, false) == Chord.AltS &&
                Shortcuts.Match(Keys.A, true, false, false, false) == Chord.AltA &&
                Shortcuts.Match(Keys.S, false, true, true, false) == Chord.WinShiftS &&
                Shortcuts.Match(Keys.PrintScreen, false, false, false, false) == Chord.PrintScreen, "四组截图键");
            Assert(Shortcuts.Match(Keys.S, false, false, false, true) == null &&
                Shortcuts.Match(Keys.S, true, false, false, true) == null &&
                Shortcuts.Match(Keys.PrintScreen, false, true, false, false) == null &&
                Shortcuts.Match(Keys.PrintScreen, true, false, false, false) == null, "不占用保存、AltGr 和组合截图键");
            var html = Target.Html([1, 2, 3], "草稿 <b>&");
            var bytes = System.Text.Encoding.UTF8.GetBytes(html);
            int Offset(string name) => int.Parse(html.Split(name + ":")[1][..10]);
            Assert(Offset("EndHTML") == bytes.Length &&
                System.Text.Encoding.UTF8.GetString(bytes[Offset("StartFragment")..Offset("EndFragment")])
                    == "<img src=\"data:image/png;base64,AQID\"><br>草稿 &lt;b&gt;&amp;", "中文图文片段边界与转义");
            return 0;
        }
        Application.SetHighDpiMode(HighDpiMode.PerMonitorV2);

        using var lab = new Lab();
        int result = 1;
        lab.Shown += async (_, _) =>
        {
            try
            {
                if (args.Contains("--coexist")) await lab.Coexist();
                else
                {
                    await lab.KeysTest();
                    await lab.OutputTest(args.Contains("--speech"), args.Contains("--external"));
                }
                result = 0;
            }
            catch (Exception e) { Console.Error.WriteLine(e); }
            finally { lab.Close(); }
        };
        Application.Run(lab);
        return result;
    }
}
