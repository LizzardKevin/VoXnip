using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text;
using static VoXnip.Check.Native;

namespace VoXnip.Check;

internal sealed class Failure(string message) : Exception(message);

internal sealed class Lab : Form
{
    readonly string exe;
    readonly Pattern pattern = new();
    readonly Point initialCursor = Cursor.Position;
    readonly WinEvent detectOverlay;
    Process? app;
    TestClipboard clipboard = null!;
    Point? lastPointer;
    int original, shown;
    string? registered;
    bool interrupted, finished;
    const string AltA = "Alt+A", Backup = "Ctrl+Shift+F9", MouseBack = "鼠标后退侧键";

    public Lab(string path)
    {
        exe = path;
        FormBorderStyle = FormBorderStyle.None;
        StartPosition = FormStartPosition.Manual;
        AutoScaleMode = AutoScaleMode.None;
        ShowInTaskbar = false;
        TopMost = true;
        Bounds = pattern.Desktop;
        detectOverlay = (_, _, hwnd, obj, child, _, _) =>
        {
            if (obj == 0 && child == 0 && IsOverlay(hwnd)) shown++;
        };
    }

    protected override void OnPaint(PaintEventArgs e) => e.Graphics.DrawImageUnscaled(pattern.Image, 0, 0);
    protected override void OnFormClosing(FormClosingEventArgs e)
    {
        if (!finished) e.Cancel = interrupted = true;
        base.OnFormClosing(e);
    }

    protected override void WndProc(ref Message m)
    {
        if (m.Msg == 0x0312 && m.WParam == 1) original++;
        if (m.Msg == 0x020B && (m.WParam >> 16) == 1) original++;
        base.WndProc(ref m);
    }

    internal static void Require(bool condition, string message)
    {
        if (!condition) throw new Failure(message);
    }

    internal static async Task Until(Func<bool> predicate, string message, int timeout = 5000)
    {
        var watch = Stopwatch.StartNew();
        while (!predicate())
        {
            Require(watch.ElapsedMilliseconds < timeout, message);
            await Task.Delay(35);
        }
    }

    static HashSet<int> Processes(params string[] names)
    {
        HashSet<int> ids = [];
        foreach (var name in names)
            foreach (var p in Process.GetProcessesByName(name))
                using (p)
                    if (!p.HasExited) ids.Add(p.Id);
        return ids;
    }

    static HashSet<int> SystemTools() => Processes("SnippingTool", "ScreenClippingHost", "ScreenSketch");

    void CheckProcess()
    {
        var live = Processes("VoXnip");
        if (app != null)
        {
            Require(!app.HasExited, "测试启动的 VoXnip 已提前退出");
            Require(live.Remove(app.Id), "测试启动的进程未以 VoXnip 名称运行");
        }
        Require(live.Count == 0, "发现另一个运行中的 VoXnip 实例，停止测试");
    }

    bool IsOverlay(nint window)
    {
        if (app == null || window == 0) return false;
        GetWindowThreadProcessId(window, out var pid);
        if (pid != app.Id) return false;
        var name = new StringBuilder(64);
        GetClassName(window, name, name.Capacity);
        return name.ToString() == "VoXnip.Capture";
    }

    void Send(nint expected, params Input[] inputs)
    {
        CheckProcess();
        Require(!interrupted && clipboard.Unchanged, "用户中断或剪贴板已变化，停止模拟输入");
        Require(pattern.Desktop == SystemInformation.VirtualScreen &&
            Screen.AllScreens.Select(s => s.Bounds).SequenceEqual(pattern.Screens), "屏幕布局已变化");
        Keys[] keys = [Keys.Menu, Keys.ControlKey, Keys.ShiftKey, Keys.LWin, Keys.RWin, Keys.LButton, Keys.RButton,
            Keys.MButton, Keys.XButton1, Keys.XButton2, Keys.A, Keys.S, Keys.F9, Keys.Escape, Keys.Enter, Keys.PrintScreen];
        Require(keys.All(k => GetAsyncKeyState(k) >= 0), "键盘或鼠标正在使用，停止模拟输入");
        var foreground = GetForegroundWindow();
        Require(expected == Handle ? foreground == Handle :
            IsOverlay(expected) && (foreground == expected || foreground == Handle),
            "前台窗口已改变，停止模拟输入");
        Require(SendInput((uint)inputs.Length, inputs, Marshal.SizeOf<Input>()) == inputs.Length, "模拟输入未完整送达");
    }

    void Press(nint expected, params Keys[] keys) => Send(expected,
        [..keys.Select(k => Input.Key(k, false)), ..keys.Reverse().Select(k => Input.Key(k, true))]);

    void Pointer(nint overlay, Point start, Point end, params Input[] actions)
    {
        Require(WindowFromPoint(start) == overlay && WindowFromPoint(end) == overlay, "截图画布被遮挡");
        Send(overlay, [Input.Move(start, pattern.Desktop), ..actions]);
        lastPointer = end;
    }

    bool RegisterCompetitor()
    {
        foreach (var (name, modifiers, key) in new[] { (AltA, 1u, Keys.A), (Backup, 6u, Keys.F9) })
        {
            if (RegisterHotKey(Handle, 1, modifiers, (uint)key))
            {
                registered = name;
                return true;
            }
            Require(Marshal.GetLastPInvokeError() == 1409, $"无法确认 {name} 的注册状态");
            Console.WriteLine($"{name} 已被其他应用注册，保留原状并使用其它组合验证注册顺序");
        }
        return false;
    }

    Keys[] RegisteredKeys() => registered switch
    {
        AltA => [Keys.LMenu, Keys.A],
        Backup => [Keys.LControlKey, Keys.LShiftKey, Keys.F9],
        _ => throw new Failure("测试窗口没有注册该组合键")
    };

    void ReleaseCompetitor()
    {
        if (registered != null) Require(UnregisterHotKey(Handle, 1), $"未能释放测试窗口的 {registered}");
        registered = null;
    }

    enum Mode { Escape, RightCancel, Enter, ToolbarCopy, DoubleSelection, DoubleBlank }

    async Task CheckRepeatedActivation(Rectangle screen)
    {
        Point p = Pattern.Target(screen).Location;
        var count = shown;
        var old = original;
        var keys = RegisteredKeys();
        for (int attempt = 1; attempt <= 3; attempt++)
        {
            Press(Handle, keys);
            await Until(() => IsOverlay(WindowFromPoint(p)) && shown == count + attempt,
                "上一次取消后未能立即开始下一次截图");
            var overlay = WindowFromPoint(p);
            // A second trigger over the active selection must never enqueue another frame.
            Press(overlay, keys);
            Press(overlay, Keys.Escape);
            await Until(() => WindowFromPoint(p) == Handle && GetForegroundWindow() == Handle,
                "连续唤起后未能取消截图");
            Require(clipboard.Unchanged, "连续取消改动了剪贴板");
        }
        await Task.Delay(220);
        Require(shown == count + 3 && WindowFromPoint(p) == Handle && clipboard.Unchanged && original == old,
            "连续取消后仍有旧选区或剪贴板写入");
        Console.WriteLine("PASS 连续三次唤起、重复触发和取消，旧画面未重新出现");
    }

    async Task Exercise(string shortcut, Mode mode, Rectangle screen)
    {
        var target = Pattern.Target(screen);
        var full = mode == Mode.DoubleBlank;
        var copy = mode is Mode.Enter or Mode.ToolbarCopy or Mode.DoubleSelection or Mode.DoubleBlank;
        if ((copy || shortcut == "Print Screen") && !clipboard.CanCopy)
        {
            Console.WriteLine($"SKIP {shortcut} 无法无损备份剪贴板，跳过可能写入的操作");
            return;
        }

        var native = SystemTools();
        var previous = original;
        var count = shown;
        var center = new Point(target.Left + 80, target.Top + 55);
        Require(WindowFromPoint(center) == Handle, "测试标靶被其他窗口遮挡");
        if (full || shortcut == "Print Screen")
        {
            if (!pattern.Screens.All(pattern.Visible))
            {
                Console.WriteLine($"SKIP {shortcut} 未完全遮住所有显示器，跳过可能复制整屏的操作");
                return;
            }
        }
        else if (copy) Require(pattern.Visible(target), "标靶像素被遮挡");

        if (shortcut == MouseBack)
        {
            Require(pattern.Visible(target), "鼠标侧键测试标靶被遮挡");
            Pointer(Handle, center, center, Input.Mouse(0x80, 1), Input.Mouse(0x100, 1));
        }
        else
        {
            Keys[] chord = shortcut switch
            {
                "Win+Shift+S" => [Keys.LWin, Keys.LShiftKey, Keys.S],
                "Print Screen" => [Keys.PrintScreen],
                AltA => [Keys.LMenu,Keys.A],
                _ when shortcut == registered => RegisteredKeys(),
                _ => throw new Failure("快捷键未由测试窗口注册")
            };
            Press(Handle, chord);
        }
        await Until(() => IsOverlay(WindowFromPoint(center)) && shown > count, $"{shortcut} 未打开测试进程的截图画布");
        var overlay = WindowFromPoint(center);
        await Task.Delay(200);
        Require(shown == count + 1 && original == previous && WindowFromPoint(center) == overlay,
            $"{shortcut} 触发次数或窗口归属错误");
        if (mode is Mode.Enter or Mode.ToolbarCopy or Mode.DoubleSelection or Mode.RightCancel)
        {
            Point a = target.Location, b = new(target.Right, target.Bottom);
            if (mode == Mode.DoubleSelection) (a, b) = (b, a);
            Pointer(overlay, a, b, Input.Mouse(2), Input.Move(b, pattern.Desktop), Input.Mouse(4));
            await Task.Delay(180);
        }
        switch (mode)
        {
            case Mode.Escape: Press(overlay, Keys.Escape); break;
            case Mode.Enter: Press(overlay, Keys.Enter); break;
            case Mode.ToolbarCopy:
                var button = new Point(target.Right - 52 * DeviceDpi / 96, target.Bottom + 33 * DeviceDpi / 96);
                Pointer(overlay, button, button, Input.Mouse(2), Input.Mouse(4));
                break;
            case Mode.RightCancel: Pointer(overlay, center, center, Input.Mouse(8), Input.Mouse(16)); break;
            default:
                var p = full ? new Point(target.Left - 30, target.Top - 30) : center;
                Pointer(overlay, p, p, Input.Mouse(2), Input.Mouse(4), Input.Mouse(2), Input.Mouse(4));
                break;
        }
        var expected = full ? pattern.Desktop : target;
        if (copy)
        {
            await Until(() => !clipboard.Unchanged, $"{shortcut} 未复制截图");
            await clipboard.Verify(pattern, expected);
        }
        await Until(() => GetForegroundWindow() == Handle && WindowFromPoint(center) == Handle,
            $"{shortcut} 结束后未回到测试窗口");
        await Task.Delay(220);
        Require(shown == count + 1 && original == previous && SystemTools().IsSubsetOf(native) &&
            GetForegroundWindow() == Handle, $"{shortcut} 重复触发或其他程序获得焦点");
        Require(clipboard.Unchanged, $"{shortcut} 意外改动剪贴板");
        string action = mode switch
        {
            Mode.Escape => "Esc 取消",
            Mode.RightCancel => "框选后右键取消",
            Mode.Enter => "框选后回车",
            Mode.ToolbarCopy => "单击工具栏复制",
            Mode.DoubleSelection => "反向框选后双击",
            _ => "双击空白处"
        };
        string result = copy ? $"复制 {expected.Width} × {expected.Height}，像素和隐私标记一致" : "剪贴板未变";
        Console.WriteLine($"PASS {shortcut} 仅触发一次，{action}，{result}");
    }

    Process StartApp(string argument) => Process.Start(new ProcessStartInfo(exe, argument)
    {
        UseShellExecute = false, WorkingDirectory = Path.GetDirectoryName(exe)!
    }) ?? throw new Failure("无法启动测试应用");

    async Task CheckSettings()
    {
        using var reopen = StartApp("");
        await Until(() => {
            app!.Refresh();
            return reopen.HasExited && app.MainWindowHandle != 0 &&
                GetWindowRect(app.MainWindowHandle, out var r) && r.right - r.left >= 600;
        }, "后台运行时再次打开未显示设置窗口", 12000);
        CheckProcess();
        nint settings = app!.MainWindowHandle;
        Require(GetWindowRect(settings, out var initial), "未能读取设置窗口尺寸");
        foreach (int delta in new[]{0, 48})
        {
            Require(SetWindowPos(settings, -1, 0, 0, initial.right - initial.left - delta,
                initial.bottom - initial.top - delta, 2), "无法调整设置窗口大小");
            await Task.Delay(850);
            Require(GetWindowRect(settings, out var rect), "未能读取设置窗口边界");
            int dpi = GetDpiForWindow(settings);
            foreach (int dx in new[]{1,-1})
            foreach (int dy in new[]{1,-1})
            {
                Rectangle Sample(int offset)
                {
                    int d = (offset * dpi + 48) / 96;
                    return new Rectangle(dx==1 ? rect.left + d : rect.right - d - 2,
                        dy==1 ? rect.top + d : rect.bottom - d - 2, 2, 2);
                }
                Require(pattern.Visible(Sample(4)), $"窗口 {rect.left},{rect.top}，{rect.right - rect.left} × {rect.bottom - rect.top} 的圆角遮住底图。方向 {dx}, {dy}");
                Require(!pattern.Visible(Sample(14)), $"窗口内部未显示，采样位置 {Sample(14)}");
            }
        }
        Console.WriteLine("PASS 从托盘常驻状态重新打开同一实例，设置中心缩放前后四角均正确透出底图");
        if (OperatingSystem.IsWindowsVersionAtLeast(10,0,22000) && !SystemInformation.HighContrast &&
            Microsoft.Win32.Registry.GetValue(@"HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize", "EnableTransparency", 1) is 1)
        {
            Require(GetWindowRect(settings, out var rect), "设置窗口已关闭");
            var x = rect.left + 75 * GetDpiForWindow(settings) / 96;
            var y = rect.top + (rect.bottom - rect.top) * 2 / 3;
            async Task<int> Underlay(Brush fill)
            {
                using (var g = Graphics.FromImage(pattern.Image))
                    g.FillRectangle(fill, x - pattern.Desktop.Left - 72, y - pattern.Desktop.Top - 72, 144, 144);
                Refresh();
                await Task.Delay(450);
                var dc = GetDC(0);
                try
                {
                    var rgb = GetPixel(dc, x, y);
                    return (int)(rgb & 255) - (int)((rgb >> 16) & 255);
                }
                finally { ReleaseDC(0, dc); }
            }
            var red = await Underlay(Brushes.Red);
            var blue = await Underlay(Brushes.Blue);
            Require(red - blue > 40, "玻璃未随下方窗口变色，请检查系统透明效果和原生背景图层");
            Console.WriteLine("PASS 玻璃随下方测试窗口实时变色");
        }
        // Exercise the same capture entry as both tray commands while settings is visible.
        using var request = StartApp("--capture");
        var target = Pattern.Target(Screen.PrimaryScreen!.Bounds);
        var start = target.Location;
        var end = new Point(target.Right, target.Bottom);
        await Until(() => request.HasExited && IsOverlay(WindowFromPoint(start)), "未从设置切换至截图");
        var overlay = WindowFromPoint(start);
        await Task.Delay(200);
        Pointer(overlay, start, end, Input.Mouse(2), Input.Move(end,pattern.Desktop), Input.Mouse(4));
        await Until(() => pattern.Visible(Rectangle.Inflate(target, -8, -8)), "截图中仍残留设置窗口");
        Press(overlay, Keys.Escape);
        await Until(() => WindowFromPoint(start) == Handle && GetForegroundWindow() == Handle,
            "从设置进入截图并取消后未回到原窗口");
        Require(clipboard.Unchanged, "取消从设置发起的截图后，剪贴板已改变");
        Console.WriteLine("PASS 托盘和设置共用的截图入口会先收起设置，取消保留剪贴板");
    }

    async Task RunApp(bool registerFirst)
    {
        CheckProcess();
        if (registerFirst && !RegisterCompetitor()) return;
        var primary = Screen.PrimaryScreen!.Bounds;
        var hook = nint.Zero;
        bool ready = false;
        app = StartApp("--background");
        try
        {
            await Until(() =>
            {
                CheckProcess();
                if (!EventWaitHandle.TryOpenExisting($@"Local\VoXnip.Ready.{app.Id}", out var signal)) return false;
                using (signal) return signal.WaitOne(0);
            }, "未收到验收构建就绪信号", 15000);
            ready = true;
            clipboard.Track(app.Id);
            hook = SetWinEventHook(0x8002, 0x8002, 0, detectOverlay, (uint)app.Id, 0, 0);
            Require(hook != 0, "无法统计截图窗口出现次数");
            if (registerFirst)
            {
                await Exercise(registered!, Mode.Escape, primary);
            }
            else
            {
                if (RegisterCompetitor()) await Exercise(registered!, Mode.RightCancel, primary);
                else await Exercise("Win+Shift+S", Mode.RightCancel, primary);
                if (registered!=AltA) await Exercise(AltA, Mode.Escape, primary);
                await Exercise(MouseBack, Mode.Escape, primary);
                await Exercise("Win+Shift+S", Mode.Escape, primary);
                await Exercise("Print Screen", Mode.Escape, primary);
                if (registered != null) await CheckRepeatedActivation(primary);
                foreach (var screen in pattern.Screens)
                    await Exercise("Win+Shift+S", Mode.Enter, screen);
                await Exercise(registered ?? "Win+Shift+S", Mode.DoubleSelection, primary);
                await Exercise("Win+Shift+S", Mode.ToolbarCopy, primary);
                await Exercise("Win+Shift+S", Mode.DoubleBlank, primary);
                await CheckSettings();
            }
        }
        finally
        {
            if (hook != 0) UnhookWinEvent(hook);
            try
            {
                if (ready)
                {
                    CheckProcess();
                    using var quit = StartApp("--quit");
                    await Until(() => quit.HasExited && app.HasExited, "测试应用未能正常退出", 8000);
                    Require(quit.ExitCode == 0 && app.ExitCode == 0, "测试应用退出异常");
                }
            }
            finally
            {
                if (!app.HasExited) app.Kill();
                app.Dispose();
                app = null;
            }
        }
        CheckProcess();
        if (registered != null)
        {
            var old = original;
            Press(Handle, RegisteredKeys());
            await Until(() => original > old, $"退出后 {registered} 未返回原处理窗口");
            await Task.Delay(180);
            Require(original == old + 1, $"退出后 {registered} 重复触发");
            Console.WriteLine("PASS " + (registerFirst ? "测试窗口先注册" : "测试窗口后注册") + $"，退出后 {registered} 恢复");
        }
        ReleaseCompetitor();
    }

    async Task Run()
    {
        clipboard = new TestClipboard(Handle);
        try
        {
            var d = pattern.Desktop;
            Require(SetWindowPos(Handle, -1, d.Left, d.Top, d.Width, d.Height, 0x40), "测试屏幕初始化失败");
            SetForegroundWindow(Handle);
            Refresh();
            await Task.Delay(180);
            if(GetForegroundWindow()!=Handle)
            {
                var target=Pattern.Target(Screen.PrimaryScreen!.Bounds);
                var point=new Point(target.X+32,target.Y+32);
                Require(WindowFromPoint(point)==Handle && pattern.Visible(target)
                    && GetAsyncKeyState(Keys.LButton)>=0 && GetAsyncKeyState(Keys.RButton)>=0,
                    "测试窗口被遮挡，停止激活");
                Input[] click=[Input.Move(point,d),Input.Mouse(2),Input.Mouse(4)];
                Require(SendInput(3,click,Marshal.SizeOf<Input>())==3,"测试窗口无法激活");
                lastPointer=point;
            }
            await Until(() => GetForegroundWindow() == Handle, "测试窗口未获得焦点");
            await clipboard.Snapshot();
            Console.WriteLine($"测试范围为 {pattern.Screens.Length} 块显示器，{d.Width} × {d.Height} 物理像素");
            await RunApp(true);
            await RunApp(false);
        }
        finally
        {
            try { await clipboard.Restore(); }
            finally
            {
                clipboard.Dispose();
                ReleaseCompetitor();
                if (GetForegroundWindow() == Handle && Cursor.Position == lastPointer) Cursor.Position = initialCursor;
            }
        }
    }

    [STAThread]
    static int Main(string[] args)
    {
        Application.SetHighDpiMode(HighDpiMode.PerMonitorV2);
        if (args.Length != 1 || !Path.IsPathFullyQualified(args[0]) || !File.Exists(args[0]) ||
            !Path.GetFileName(args[0]).Equals("VoXnip.exe", StringComparison.OrdinalIgnoreCase))
        {
            Console.Error.WriteLine("请传入验收构建 VoXnip.exe 的绝对路径");
            return 1;
        }
        if (Processes("VoXnip").Count != 0)
        {
            Console.Error.WriteLine("已有 VoXnip 正在运行，未启动测试");
            return 1;
        }
        using var lab = new Lab(args[0]);
        var result = 1;
        lab.Shown += async (_, _) =>
        {
            try { await lab.Run(); result = 0; }
            catch (Failure e) { Console.Error.WriteLine("FAIL " + e.Message); }
            catch (Exception e) { Console.Error.WriteLine($"FAIL {e.GetType().Name} ({e.HResult:X8})"); }
            finally { lab.finished = true; lab.Close(); }
        };
        Application.Run(lab);
        lab.pattern.Dispose();
        return result;
    }
}
