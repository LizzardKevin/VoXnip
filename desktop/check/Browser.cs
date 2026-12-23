using System.Diagnostics;
using static VoXnip.Check.Native;

namespace VoXnip.Check;

internal sealed partial class Lab
{
    nint browserWindow;
    enum Confirm { Enter, Toolbar, DoubleClick, MovingPointer, CopyOnly, Refocus, MovedCaret, Scroll }

    async Task CheckBrowser(Rectangle screen)
    {
        Require(clipboard.CanCopy, "本轮剪贴板不能完整恢复，跳过浏览器写入");
        Require(screen.Width >= 1550, "浏览器和像素标靶需要独立显示空间");
        var qt = suite == "--qt";
        var qt5 = Environment.GetEnvironmentVariable("VOXNIP_QT_VERSION") == "5";
        var engine = qt ? (qt5 ? "Qt 5" : "Qt 6") : "Chromium";
        var script = Path.GetFullPath(Path.Combine(AppContext.BaseDirectory, "../../..", qt ? "qt_input.py" : "browser.cjs"));
        using var host = Process.Start(new ProcessStartInfo(qt ? "python" : "node")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            ArgumentList = { script }
        }) ?? throw new Failure("无法打开独立浏览器");
        async Task<string> Ask(string cmd)
        {
            await host.StandardInput.WriteLineAsync(cmd);
            return await host.StandardOutput.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(6)) ?? throw new Failure("验收页面已关闭");
        }
        try
        {
            var hello = await host.StandardOutput.ReadLineAsync().WaitAsync(TimeSpan.FromSeconds(14));
            Require(hello?.StartsWith("pid:") == true, "未能确认测试浏览器");
            using var browser = Process.GetProcessById(int.Parse(hello![4..]));
            await Until(() =>
            {
                browser.Refresh();
                return browser.MainWindowHandle != 0 && browser.MainWindowTitle.Contains("VoXnip verification");
            }, "等待独立浏览器超时");
            browserWindow = browser.MainWindowHandle;
            Require(SetWindowPos(browserWindow, -1, screen.Left + 12, screen.Top + 50, 617, 510, 0x40), "浏览器放置失败");
            var target = Pattern.Target(screen);
            async Task Case(string id, bool paste, bool change = false, bool note = false, bool voice = false, bool replay = false, Confirm via = Confirm.Enter)
            {
                CheckProcess();
                Require(await Ask(id) == id, "页面控件未获得焦点");
                SetForegroundWindow(browserWindow);
                await Until(() => GetForegroundWindow() == browserWindow, "浏览器焦点验证失败");
                await Task.Delay(250);
                Require(pattern.Visible(target), "测试选区被挡住");
                Press(browserWindow, Keys.LWin, Keys.LShiftKey, Keys.S);
                await Until(() => IsOverlay(WindowFromPoint(target.Location)), "浏览器前台无法进入截图");
                var overlay = WindowFromPoint(target.Location);
                var end = new Point(target.Right, target.Bottom);
                Pointer(overlay, target.Location, end, Input.Mouse(2), Input.Move(end, pattern.Desktop), Input.Mouse(4));
                await Until(() => GetForegroundWindow() == overlay, "截图未取得焦点");
                if (replay)
                {
                    Press(overlay, Keys.R);
                    await Task.Delay(130);
                    var a = new Point(target.X + 12, target.Y + 20);
                    var b = new Point(target.X + 94, target.Y + 90);
                    Pointer(overlay, a, b, Input.Mouse(2), Input.Move(b, pattern.Desktop), Input.Mouse(4));
                    await Task.Delay(140);
                    Press(overlay, Keys.V);
                    await Task.Delay(110);
                }
                if (voice)
                {
                    var audio = new FileInfo(Environment.GetEnvironmentVariable("VOXNIP_TEST_AUDIO")!);
                    var microphone = new Point(target.Right - 310, target.Bottom + 30);
                    Require(DeviceDpi == 96 && audio.Exists, "整图样音需要 100% 缩放和离线样音");
                    Pointer(overlay, microphone, microphone, Input.Mouse(2), Input.Mouse(4));
                    await Task.Delay(checked((int)(audio.Length / 64)) + 360);
                    Pointer(overlay, microphone, microphone, Input.Mouse(2), Input.Mouse(4));
                    await Until(() =>
                    {
                        Require(IsOverlay(overlay), "语音编辑器不在前台");
                        var field = FindWindowEx(overlay, 0, "Edit", null);
                        var data = new System.Text.StringBuilder(4096);
                        return field != 0 && ReadText(field, 0xd, 4096, data, 2, 400, out _) != 0 &&
                            data.ToString().Contains("蓝色");
                    }, "语音未转成独立说明", 10000);
                    Press(overlay, Keys.Escape);
                    await Task.Delay(160);
                }
                else if (note)
                {
                    // Voice menu → independent note. Exercise the real native
                    // EDIT and make sure Enter never submits the target form.
                    int Px(int n) => (int)Math.Round(n * DeviceDpi / 96d);
                    var microphone = new Point(target.Right - Px(310), target.Bottom + Px(30));
                    Pointer(overlay, microphone, microphone, Input.Mouse(8), Input.Mouse(16));
                    await Task.Delay(165);
                    Press(overlay, Keys.Down);
                    await Task.Delay(100);
                    Press(overlay, Keys.Enter);
                    await Task.Delay(180);
                    async Task Type(string value)
                    {
                        Require(IsOverlay(overlay) && GetForegroundWindow() == overlay, "未留在测试编辑区");
                        Send(overlay, [..value.SelectMany(c => new[]{Input.Unicode(c,false),Input.Unicode(c,true)})]);
                        await Task.Delay(150);
                    }
                    await Type("图①请调整");
                    Press(overlay, Keys.Enter);
                    await Task.Delay(120);
                    await Type("VoXnip 透明度");
                    Press(overlay, Keys.Escape);
                    await Task.Delay(180);
                    Require(IsOverlay(overlay), "说明中的回车或 Esc 结束了截图");
                }
                if (via == Confirm.Refocus) Require(await Ask("delay") == "delay", "无法准备延后恢复焦点");
                if (via == Confirm.MovedCaret) Require(await Ask("move") == "move", "无法移动测试光标");
                var alternative = qt ? "search" : "plain";
                if (change) Require(await Ask(alternative + " passive") == alternative, "未能切换同一窗口中的控件");
                await Task.Delay(175);
                bool moved = false;
                var simulateMouse = via is Confirm.MovingPointer or Confirm.Scroll;
                if (simulateMouse)
                {
                    clipboard.StartReader(45, () =>
                    {
                        // While a clipboard viewer holds the new image, move a few
                        // pixels over our test surface without clicking anything.
                        Thread.Sleep(18);
                        var hostWindow = GetForegroundWindow();
                        if (hostWindow != browserWindow && hostWindow != overlay) return;
                        var at = Cursor.Position;
                        if (at != lastPointer) return;
                        var next = new Point(at.X + 8, at.Y + 4);
                        if (WindowFromPoint(at) != overlay && WindowFromPoint(at) != Handle) return;
                        var mouse = via == Confirm.Scroll
                            ? new[] { Input.Mouse(0x0800, 120) }
                            : new[] { Input.Move(next, pattern.Desktop) };
                        moved = SendInput(1, mouse, System.Runtime.InteropServices.Marshal.SizeOf<Input>()) == 1;
                        if (moved && via != Confirm.Scroll) lastPointer = next;
                    });
                }
                try
                {
                    if (via == Confirm.Toolbar || simulateMouse)
                    {
                        var done = new Point(target.Right - 45 * DeviceDpi / 96, target.Bottom + 30 * DeviceDpi / 96);
                        Pointer(overlay, done, done, Input.Mouse(2), Input.Mouse(4));
                    }
                    else if (via == Confirm.DoubleClick)
                    {
                        var p = new Point(target.Left + 80, target.Top + 45);
                        Pointer(overlay, p, p, Input.Mouse(2), Input.Mouse(4), Input.Mouse(2), Input.Mouse(4));
                    }
                    else if (via == Confirm.CopyOnly) Press(overlay, Keys.LControlKey, Keys.C);
                    else Press(overlay, Keys.Enter);
                    await Until(() => !clipboard.Unchanged && GetForegroundWindow() == browserWindow, "未返回原测试窗口", replay ? 18000 : 5000);
                }
                finally
                {
                    if (simulateMouse) clipboard.StopReader();
                }
                await Task.Delay(365);
                var actual = await Ask("read");
                if (replay)
                {
                    await clipboard.VerifyReplay(app!.Id, target.Size, voice);
                    Require(actual == "draft:2:image/png,video/mp4", "接收端未同时拿到图和视频，实际 " + actual);
                    Require(await Ask("note") == (voice ? "voice" : "exact"), "接收端的说明不匹配，或意外包含本机路径");
                    Console.WriteLine("PASS 已收到 PNG、MP4 和可编辑文字，没有触发发送");
                    return;
                }
                await clipboard.Verify(pattern, target);
                if (simulateMouse) Require(moved, "未完成松手后的鼠标操作模拟");
                Require(actual == (paste ? $"{id}:1:image/png" : "none"), $"{id} · {via} 切换 {change} 预期粘贴 {paste}，实际 {actual}");
                if (voice)
                {
                    Require(await Ask("note") == "voice", "图片和转写没有一起进入草稿");
                    Console.WriteLine("PASS 离线中文转写和原图同时进入草稿，没有自动发送");
                }
                else if (note)
                {
                    var received = await Ask("note");
                    var expected = paste && id == "draft" ? "exact" : "empty";
                    Require(received == expected, $"图文分离检查未通过，{id} 应为 {expected}，得到 {received}");
                    Console.WriteLine("PASS 图文分离 · " + (expected == "exact" ? "一次粘贴图片和可编辑的两行说明，没有按回车" : "非目标控件未收到说明"));
                }
                Console.WriteLine($"PASS {engine} · {via} · {id} {(change ? "同窗切换" : "")} · {(paste ? "仅一次图片粘贴" : "仅复制")}");
            }
            await RunApp(false, qt ? null : browser.Id, async () =>
            {
                if (suite == "--agent")
                {
                    Require(await Ask("draft agent") == "draft", "测试草稿未获得焦点");
                    SetForegroundWindow(browserWindow);
                    await Until(() => GetForegroundWindow() == browserWindow, "未回到测试草稿");
                    await CheckAgent(screen);
                    Require(await Ask("read") == "draft:1:image/png", "应回填一张图片，不应发送");
                    Require(await Ask("agent") == "complete", "没有保留原草稿、两条标注及语音说明");
                    Console.WriteLine("PASS 真实图片和可编辑清单进入本机助手输入框，原草稿保留，没有发送");
                    return;
                }
                if (qt)
                {
                    await Case("chat", true);
                    await Case("chat", true, via: Confirm.Toolbar);
                    await Case("chat", true, via: Confirm.DoubleClick);
                    await Case("chat", false, via: Confirm.CopyOnly);
                    await Case("search", false);
                    await Case("selected", false);
                    await Case("locked", false);
                    await Case("chat", false, change: true);
                    await Case("draft", true);
                    await Case("draft", false, via: Confirm.MovedCaret);
                    await Case("chat", true, via: Confirm.MovingPointer);
                    await Case("chat", false, via: Confirm.Scroll);
                    await Case("chat", true, via: Confirm.Refocus);
                    // Qt 5.15.2 in this fixture exposes no AutomationId. An
                    // unnamed generic editor must never be mistaken for chat.
                    await Case("byid", !qt5);
                    return;
                }
                await Case("draft", true);
                await Case("draft", true, note: true);
                if (File.Exists(Environment.GetEnvironmentVariable("VOXNIP_TEST_AUDIO")))
                    await Case("draft", true, voice: true, replay: true);
                await Case("draft", true, note: true, replay: true);
                await Case("plain", true, note: true);
                await Case("text", true);
                await Case("draft", false, change: true, note: true);
                await Case("secret", false);
                await Case("button", false);
            });
        }
        finally
        {
            browserWindow = 0;
            if (!host.HasExited)
            {
                await host.StandardInput.WriteLineAsync("exit");
                host.StandardInput.Close();
                await host.WaitForExitAsync().WaitAsync(TimeSpan.FromSeconds(10));
            }
        }
    }
}
