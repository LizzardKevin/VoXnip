using System.Diagnostics;
using System.IO;
using System.Drawing.Imaging;
using System.Text;
using System.Runtime.InteropServices;
using System.Windows.Automation;
using System.ComponentModel;

namespace VoXnip;

internal static class Speech
{
    public static string Root => FindRoot();
    private static string FindRoot()
    {
        for (var d = new DirectoryInfo(AppContext.BaseDirectory); d != null; d = d.Parent)
            if (File.Exists(Path.Combine(d.FullName, "speech", "transcribe.py"))) return d.FullName;
        throw new IOException("请在项目目录内运行，才能找到转写组件。");
    }
    internal static async Task<string> Transcribe(string file, CancellationToken token)
    {
        var start = new ProcessStartInfo("python")
        {
            UseShellExecute = false,
            CreateNoWindow = true,
            WorkingDirectory = Root,
            RedirectStandardError = true,
            RedirectStandardOutput = true,
            StandardOutputEncoding = Encoding.UTF8,
            StandardErrorEncoding = Encoding.UTF8,
            ArgumentList = { "-X", "utf8", "speech/transcribe.py", file }
        };
        using var proc = Process.Start(start) ?? throw new IOException("无法打开转写组件。");
        using var stop = token.Register(() =>
        {
            try { if (!proc.HasExited) proc.Kill(true); }
            catch (InvalidOperationException) { }
            catch (Win32Exception) { }
        });
        var output = proc.StandardOutput.ReadToEndAsync(token);
        var errors = proc.StandardError.ReadToEndAsync(token);
        await proc.WaitForExitAsync(token);
        var result = (await output).Trim();
        var reason = (await errors).Trim();
        if (proc.ExitCode != 0 || result.Length == 0)
            throw new IOException(reason.Length is > 0 and < 150 ? reason : "无法识别这段声音，请换一个音频文件。");
        return result;
    }
}

internal sealed record Target(nint Window, nint Focus, uint ProcessId, string Title, string Field)
{
    [StructLayout(LayoutKind.Sequential)]
    private struct GuiInfo
    {
        public int Size, Flags;
        public nint Active, Focus, Capture, MenuOwner, MoveSize, Caret;
        public Rectangle CaretBounds;
    }
    [DllImport("user32.dll")] internal static extern nint GetForegroundWindow();
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(nint h, out uint pid);
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint thread, ref GuiInfo info);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassNameW(nint h, [Out] char[] text, int size);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowTextW(nint h, [Out] char[] text, int size);
    [DllImport("user32.dll")] static extern bool IsWindowEnabled(nint hwnd);
    [DllImport("user32.dll")] static extern int GetWindowLongW(nint hwnd, int index);
    [DllImport("user32.dll")] static extern nint SendMessageTimeoutW(nint hwnd, uint msg, nint wp, nint lp, uint flags, uint timeout, out nint result);
    [DllImport("user32.dll")] static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll")] static extern nint GetOpenClipboardWindow();

    // Restrict custom editors to identifiable composers. A browser window or an
    // arbitrary UI Automation Edit alone is not evidence of an image target.
    private static string? Composer(uint pid)
    {
        using var app = Process.GetProcessById((int)pid);
        var name = app.ProcessName.ToLowerInvariant();
        if (name is not ("wechat" or "weixin" or "codex")) return null;
        var element = AutomationElement.FocusedElement;
        if (element is null) return null;
        var x = element.Current;
        if (x.ProcessId != pid || x.IsPassword || !x.IsEnabled || !x.HasKeyboardFocus ||
            (x.ControlType != ControlType.Edit && x.ControlType != ControlType.Document)) return null;
        var signature = x.AutomationId + " " + x.ClassName + " " + x.Name;
        if (new[] { "搜索", "查找", "Search", "Find" }.Any(word => signature.Contains(word, StringComparison.OrdinalIgnoreCase)))
            return null;
        string[] expected = name == "codex" ? ["ProseMirror", "prompt-textarea", "Ask Codex", "向 Codex", "输入提示", "给 Codex"]
            : ["chatinput", "ChatInputField", "消息输入", "输入消息", "Message input", "消息编辑"];
        if (!expected.Any(word => signature.Contains(word, StringComparison.OrdinalIgnoreCase))) return null;
        return name + "|" + string.Join('.', element.GetRuntimeId()) + "|" + signature;
    }

    internal static Target? Remember(nint window, bool starting = false)
    {
        if (window == 0 || window != GetForegroundWindow()) return null;
        uint tid = GetWindowThreadProcessId(window, out var pid);
        var info = new GuiInfo { Size = Marshal.SizeOf<GuiInfo>() };
        if (tid == 0 || !GetGUIThreadInfo(tid, ref info) || info.Active != window || info.Focus == 0 ||
            !IsWindowEnabled(info.Focus) || (!starting && (info.Flags & 0x1c) != 0)) return null;
        var buf = new char[512];
        string title = new(buf, 0, GetWindowTextW(window, buf, buf.Length));
        string cls = new(buf, 0, GetClassNameW(info.Focus, buf, buf.Length));
        if (cls.StartsWith("RichEdit", StringComparison.OrdinalIgnoreCase) ||
            cls.StartsWith("WindowsForms10.RichEdit", StringComparison.OrdinalIgnoreCase))
        {
            const int readOnlyOrPassword = 0x800 | 0x20;
            if ((GetWindowLongW(info.Focus, -16) & readOnlyOrPassword) != 0) return null;
            return new(window, info.Focus, pid, title, "rich");
        }
        try
        {
            var id = Composer(pid);
            return id == null ? null : new(window, info.Focus, pid, title, id);
        }
        catch (Exception ex) when (ex is ElementNotAvailableException or InvalidOperationException or
            ArgumentException or COMException or Win32Exception or UnauthorizedAccessException)
        { return null; }
    }

    internal async Task<bool> Paste(uint stamp, bool withNote)
    {
        // The clipboard history listener may still have the clipboard open.
        // Wait for readers before the one paste, never repeat a submitted paste.
        await Task.Delay(65);
        for (int i = 0; i < 8 && GetOpenClipboardWindow() != 0; i++) await Task.Delay(15);
        if (GetOpenClipboardWindow() != 0) return false;
        if (this != Remember(Window) || GetClipboardSequenceNumber() != stamp) return false;
        if (Field == "rich")
        {
            const uint canPaste = 0x432, pasteSpecial = 0x440;
            int format = withNote ? DataFormats.GetFormat(DataFormats.Rtf).Id : 8;
            if (SendMessageTimeoutW(Focus, canPaste, format, 0, 2, 500, out var ok) == 0 || ok == 0 ||
                this != Remember(Window) || GetClipboardSequenceNumber() != stamp) return false;
            return SendMessageTimeoutW(Focus, pasteSpecial, format, 0, 2, 800, out _) != 0;
        }
        if (Shortcuts.Down(Keys.Menu) || Shortcuts.Down(Keys.ControlKey) || Shortcuts.Down(Keys.ShiftKey)
            || Shortcuts.Down(Keys.LWin) || Shortcuts.Down(Keys.RWin) || Window != GetForegroundWindow()) return false;
        SendKeys.SendWait("^v");
        return true;
    }

    // CF_HTML offsets are UTF-8 byte offsets, including the header.
    internal static string Html(byte[] png, string text)
    {
        const string layout = "Version:1.0\r\nStartHTML:{0:D10}\r\nEndHTML:{1:D10}\r\nStartFragment:{2:D10}\r\nEndFragment:{3:D10}\r\n";
        const string begin = "<html><body><!--StartFragment-->", end = "<!--EndFragment--></body></html>";
        var body = "<img src=\"data:image/png;base64," + Convert.ToBase64String(png) + "\"><br>" +
            System.Net.WebUtility.HtmlEncode(text).Replace("\n", "<br>");
        int start = string.Format(layout, 0, 0, 0, 0).Length, fragment = start + begin.Length;
        int finish = fragment + Encoding.UTF8.GetByteCount(body);
        return string.Format(layout, start, finish + end.Length, fragment, finish) + begin + body + end;
    }

    internal static uint Publish(Bitmap image, string note)
    {
        var data = new DataObject();
        data.SetImage(image);
        using var png = new MemoryStream();
        image.Save(png, ImageFormat.Png);
        png.Position = 0;
        data.SetData("PNG", false, png);
        if (note.Length > 0)
        {
            data.SetText(note, TextDataFormat.UnicodeText);
            var bytes = png.ToArray();
            data.SetData(DataFormats.Html, false, Html(bytes, note));
            double scale = Math.Min(1, Math.Min(560.0 / image.Width, 380.0 / image.Height));
            var rtf = new StringBuilder(@"{\rtf1\ansi\deff0{\fonttbl{\f0 Microsoft YaHei UI;}}\f0\fs22 {\pict\pngblip");
            rtf.Append(@"\picw").Append(image.Width).Append(@"\pich").Append(image.Height)
                .Append(@"\picwgoal").Append((int)(image.Width * scale * 15))
                .Append(@"\pichgoal").Append((int)(image.Height * scale * 15)).Append(' ');
            rtf.Append(Convert.ToHexString(bytes)).Append(@"}\par ");
            foreach (char ch in note)
                if (ch == '\n') rtf.Append(@"\par ");
                else if (ch != '\r') rtf.Append(@"\u").Append((short)ch).Append('?');
            data.SetData(DataFormats.Rtf, false, rtf.Append('}').ToString());
        }
        Clipboard.SetDataObject(data, true);
        return GetClipboardSequenceNumber();
    }
}
