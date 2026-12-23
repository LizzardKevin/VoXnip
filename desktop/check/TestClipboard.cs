using System.Runtime.InteropServices;
using static VoXnip.Check.Lab;

namespace VoXnip.Check;

internal sealed class TestClipboard(nint window) : IDisposable
{
    [DllImport("user32.dll")] static extern bool OpenClipboard(nint owner);
    [DllImport("user32.dll")] static extern bool CloseClipboard();
    [DllImport("user32.dll")] static extern bool AddClipboardFormatListener(nint owner);
    [DllImport("user32.dll")] static extern bool RemoveClipboardFormatListener(nint owner);
    [DllImport("user32.dll")] static extern bool IsClipboardFormatAvailable(uint format);
    [DllImport("user32.dll")] static extern bool EmptyClipboard();
    [DllImport("user32.dll")] static extern uint GetClipboardSequenceNumber();
    [DllImport("user32.dll", SetLastError = true)] static extern uint EnumClipboardFormats(uint previous);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern uint RegisterClipboardFormat(string name);
    [DllImport("user32.dll")] static extern nint GetClipboardData(uint format);
    [DllImport("user32.dll")] static extern nint SetClipboardData(uint format, nint memory);
    [DllImport("kernel32.dll")] static extern nint GlobalAlloc(uint flags, nuint size);
    [DllImport("kernel32.dll")] static extern nint GlobalLock(nint memory);
    [DllImport("kernel32.dll")] static extern bool GlobalUnlock(nint memory);
    [DllImport("kernel32.dll")] static extern nuint GlobalSize(nint memory);
    [DllImport("kernel32.dll")] static extern nint GlobalFree(nint memory);

    const uint Bitmap = 2, Dib = 8, UnicodeText = 13, DibV5 = 17;
    // OLE generates these process-specific transport records. Copying their
    // bytes to a new clipboard owner would expose stale object references.
    readonly uint[] oleMetadata = [RegisterClipboardFormat("DataObject"), RegisterClipboardFormat("Ole Private Data")];
    // A Chromium text copy also contains its HTML representation and source
    // annotations. Preserve those blocks byte-for-byte along with Unicode text.
    readonly uint[] browserText = [
        RegisterClipboardFormat("HTML Format"),
        RegisterClipboardFormat("Chromium Web Custom MIME Data Format"),
        RegisterClipboardFormat("Chromium internal source RFH token"),
        RegisterClipboardFormat("Chromium internal source URL")
    ];
    static readonly string[] ImageFormats = [
        "application/x-capturer-status",
        "WeChatScreenshotFormat",
        "PNG",
        "image/png",
        "image/bmp",
        "image/jpeg",
        "image/jpg",
        "image/pbm",
        "image/pgm",
        "image/ppm",
        "image/webp",
        "image/xbm",
        "image/xpm"
    ];
    readonly uint[] privacy = [
        RegisterClipboardFormat("ExcludeClipboardContentFromMonitorProcessing"),
        RegisterClipboardFormat("CanIncludeInClipboardHistory"),
        RegisterClipboardFormat("CanUploadToCloudClipboard")
    ];
    uint sequence;
    readonly Dictionary<uint, byte[]> original = [];
    readonly Dictionary<uint, nint> prepared = [];
    uint ownerFormat;
    public bool CanCopy { get; private set; }
    public bool Unchanged => sequence == GetClipboardSequenceNumber();
    int readerDelay;
    Action? duringRead;
    public bool ReadTestImage { get; private set; }

    public void StartReader(int delay, Action? whileReading = null)
    {
        Require(CanCopy && Unchanged && ownerFormat != 0 && AddClipboardFormatListener(window),
            "不能只读检查本次测试图片");
        ReadTestImage = false;
        readerDelay = delay;
        duringRead = whileReading;
    }

    public void StopReader()
    {
        readerDelay = 0;
        duringRead = null;
        Require(RemoveClipboardFormatListener(window), "未能停止验收窗口的图片通知");
    }

    // Simulate the destination synchronously reading several bitmap formats.
    // Only inspect the app's tagged synthetic image, never other clipboard data.
    public void OnClipboardChange()
    {
        if (readerDelay == 0 || ReadTestImage || Unchanged || !IsClipboardFormatAvailable(ownerFormat)) return;
        if (!SpinWait.SpinUntil(() => OpenClipboard(window), 16)) return;
        try
        {
            if (!IsClipboardFormatAvailable(ownerFormat) || !IsClipboardFormatAvailable(Dib)) return;
            ReadTestImage = GetClipboardData(DibV5) != 0 && GetClipboardData(Bitmap) != 0 &&
                GetClipboardData(RegisterClipboardFormat("PNG")) != 0;
            if (ReadTestImage)
            {
                duringRead?.Invoke();
                Thread.Sleep(readerDelay);
            }
        }
        finally { CloseClipboard(); }
    }

    async Task Locked(Action action)
    {
        await Until(() => OpenClipboard(window), "剪贴板正忙，无法安全验证");
        try { action(); }
        finally { CloseClipboard(); }
    }

    static List<uint> Formats()
    {
        List<uint> formats = [];
        uint id = 0;
        while ((id = EnumClipboardFormats(id)) != 0) formats.Add(id);
        Require(Marshal.GetLastPInvokeError() == 0, "无法确认剪贴板格式");
        return formats;
    }

    static byte[]? ReadBlock(uint format)
    {
        var handle = GetClipboardData(format);
        if (handle == 0) return null;
        var size = GlobalSize(handle);
        if (size == 0 || size > (nuint)Array.MaxLength) return null;
        var p = GlobalLock(handle);
        if (p == 0) return null;
        try
        {
            var data = new byte[(int)size];
            Marshal.Copy(p, data, 0, data.Length);
            return data;
        }
        finally { GlobalUnlock(handle); }
    }

    // Reserve the complete restore set before allowing even the first test copy.
    bool Prepare(uint format)
    {
        var data = ReadBlock(format);
        if (data == null) return false;
        original.Add(format, data);
        var copy = GlobalAlloc(0x42, (nuint)data.Length);
        if (copy == 0) return false;
        prepared.Add(format, copy);
        if (GlobalSize(copy) != (nuint)data.Length) return false;
        var p = GlobalLock(copy);
        if (p == 0) return false;
        try { Marshal.Copy(data, 0, p, data.Length); }
        finally { GlobalUnlock(copy); }
        return true;
    }

    public Task Snapshot() => Locked(() =>
    {
        var images = ImageFormats.Select(RegisterClipboardFormat).ToHashSet();
        Require(!privacy.Contains(0u) && !images.Contains(0) && !browserText.Contains(0u), "无法注册剪贴板格式");
        var formats = Formats().Except(oleMetadata).ToList();
        var text = formats.Contains(UnicodeText) &&
            formats.All(f => f is 1 or 7 or UnicodeText or 16 || privacy.Contains(f) || browserText.Contains(f));
        var image = (formats.Contains(Dib) || formats.Contains(DibV5)) &&
            formats.All(f => f is Bitmap or Dib or DibV5 || images.Contains(f) || privacy.Contains(f));
        // CF_BITMAP is a GDI handle. Windows recreates it from the original DIB bytes.
        CanCopy = formats.Count == 0 || (text || image) && formats.Where(f => f != Bitmap).All(Prepare);
        if (CanCopy && !Formats().Except(oleMetadata).ToHashSet().SetEquals(formats)) CanCopy = false;
        sequence = GetClipboardSequenceNumber();
    });

    public void Track(int pid)
    {
        ownerFormat = RegisterClipboardFormat($"VoXnip.Acceptance.{pid}");
        Require(ownerFormat != 0, "无法注册测试进程的剪贴板标记");
    }

    public Task VerifyReplay(int pid, Size expected, bool audio) => Locked(() =>
    {
        Require(ReadBlock(ownerFormat) is { Length: >= 4 }, "剪贴板不属于本次回放测试");
        var paths = ReadBlock(15) ?? throw new Failure("没有收到附件文件列表");
        Require(paths.Length > 24 && BitConverter.ToInt32(paths, 0) == 20 &&
            BitConverter.ToInt32(paths, 16) == 1, "附件列表格式错误");
        var files = System.Text.Encoding.Unicode.GetString(paths,20,paths.Length-20).Split('\0', StringSplitOptions.RemoveEmptyEntries);
        var root = Path.Combine(Path.GetTempPath(), $"VoXnip-check-{pid}", "export", "VoXnip") + Path.DirectorySeparatorChar;
        Require(files.Length == 2 && files.All(file => Path.GetFullPath(file).StartsWith(root, StringComparison.OrdinalIgnoreCase)) &&
            Path.GetFileName(files[0]) == "screen.png" && Path.GetFileName(files[1]) == "clip.mp4", "附件不是本次的截图和视频");
        var dir = Path.GetDirectoryName(files[0])!;
        Require(Path.GetDirectoryName(files[1]) == dir && File.Exists(Path.Combine(dir, "brief.md")) &&
            File.Exists(Path.Combine(dir, "timeline.json")), "资料和视频未关联");
        using var png = Image.FromFile(files[0]);
        var video = File.ReadAllBytes(files[1]);
        var jpg = File.ReadAllBytes(Path.Combine(dir, "Motion.jpg"));
        Require(png.Size == expected && video.Length > 64 && jpg.Length > video.Length &&
            jpg.AsSpan(jpg.Length-video.Length).SequenceEqual(video), "回放不一致或截取范围有误");
        Require(File.Exists(Path.Combine(dir, "voice.wav")) == audio, "原声开关没有生效");
        sequence = GetClipboardSequenceNumber();
        Console.WriteLine("PASS 实况原件与视频一致，草稿附件来自 " + dir);
    });

    public Task VerifySaved(string path) => Locked(() =>
    {
        Require(ReadBlock(ownerFormat) is { Length: >= 4 }, "原图不是验收程序复制的图片");
        var image = ReadBlock(RegisterClipboardFormat("PNG")) ?? throw new Failure("贴图未复制 PNG");
        var file = File.ReadAllBytes(path);
        Require(image.AsSpan().StartsWith(file) && image.Length - file.Length < 16, "保存和复制时图层或编码不一致");
        sequence = GetClipboardSequenceNumber();
    });

    public const string NewText = "VoXnip test · 之后复制的内容";

    public async Task CopyNewTestText()
    {
        // Replace only the synthetic image this test has already verified.
        // Retain all private markers so the usual restore path applies on failure.
        await Locked(() =>
        {
            Require(CanCopy && Unchanged && ReadBlock(ownerFormat) is { Length: >= 4 },
                "没有可替换的本次验收数据，保留剪贴板");
            var blocks = new Dictionary<uint, nint>();
            try
            {
                foreach (var id in privacy.Prepend(ownerFormat).Append(UnicodeText))
                {
                    var bytes = id == UnicodeText ? System.Text.Encoding.Unicode.GetBytes(NewText + "\0") : new byte[4];
                    var memory = GlobalAlloc(0x42, (nuint)bytes.Length);
                    Require(memory != 0, "无法准备测试文字");
                    blocks.Add(id, memory);
                    var p = GlobalLock(memory);
                    Require(p != 0, "无法写入测试文字");
                    try { Marshal.Copy(bytes, 0, p, bytes.Length); }
                    finally { GlobalUnlock(memory); }
                }
                Require(Unchanged && EmptyClipboard(), "测试图片已改变，停止模拟复制");
                foreach (var id in blocks.Keys.ToArray())
                {
                    Require(SetClipboardData(id, blocks[id]) != 0, "无法写入受保护的测试内容");
                    blocks.Remove(id);
                }
            }
            finally { foreach (var memory in blocks.Values) GlobalFree(memory); }
        });
        await VerifyText(NewText);
    }

    public Task VerifyText(string expected) => Locked(() =>
    {
        Require(ReadBlock(ownerFormat) is { Length: >= 4 }, "文本不属于此次测试");
        var value = ReadBlock(UnicodeText) ?? throw new Failure("未复制文本");
        Require(System.Text.Encoding.Unicode.GetString(value).TrimEnd('\0') == expected, "剪贴板文本不匹配");
        Require(!IsClipboardFormatAvailable(Dib) && !IsClipboardFormatAvailable(Bitmap), "复制文本时写入了图片");
        sequence = GetClipboardSequenceNumber();
    });

    public Task VerifyVision() => Locked(() =>
    {
        Require(ReadBlock(ownerFormat) is { Length: >= 4 }, "结果不属于这次测试");
        var value = ReadBlock(UnicodeText) ?? throw new Failure("未收到看图结果");
        var text = System.Text.Encoding.Unicode.GetString(value).TrimEnd('\0');
        Require(text.Contains('红') && text.Contains('绿') && text.Contains('左') && text.Contains('右'),
            "描述没有同时包含两个色块及其位置");
        sequence = GetClipboardSequenceNumber();
    });

    public Task VerifyAgent() => Locked(() =>
    {
        Require(ReadBlock(ownerFormat) is { Length: >= 4 } && IsClipboardFormatAvailable(Dib),
            "图文草稿没有收到本次截图");
        sequence = GetClipboardSequenceNumber();
    });

    public Task Verify(Pattern pattern, Rectangle area) => Locked(() =>
    {
        Require(CanCopy && !Unchanged, "截图未写入剪贴板");
        foreach (var id in privacy.Append(ownerFormat))
        {
            var marker = GetClipboardData(id);
            Require(GlobalSize(marker) >= 4, "缺少测试图片的隐私标记");
            var value = GlobalLock(marker);
            Require(value != 0, "无法读取隐私标记");
            try { Require(Marshal.ReadInt32(value) == 0, "测试图片的历史或同步设置错误"); }
            finally { GlobalUnlock(marker); }
        }
        var dib = GetClipboardData(Dib);
        Require(GlobalSize(dib) >= 40, "剪贴板没有有效位图");
        var p = GlobalLock(dib);
        Require(p != 0, "无法读取剪贴板位图");
        try
        {
            var w = Marshal.ReadInt32(p, 4);
            var h = Marshal.ReadInt32(p, 8);
            Require(Marshal.ReadInt32(p) == 40 && Marshal.ReadInt16(p, 14) == 32 && Marshal.ReadInt32(p, 16) == 0
                && w > 0 && h > 0 && 40UL + (ulong)w * (ulong)h * 4 <= GlobalSize(dib), "截图位图格式错误");
            sequence = GetClipboardSequenceNumber();
            Require(area.Size == new Size(w, h), $"预期 {area.Width} × {area.Height}，实际 {w} × {h}");
            var top = p + 40 + checked((h - 1) * w * 4);
            foreach (var screen in pattern.Screens)
            {
                var clip = Rectangle.Intersect(screen, area);
                if (clip.IsEmpty) continue;
                var start = top + ((clip.X - area.X) - (clip.Y - area.Y) * w) * 4;
                Require(pattern.Matches(clip, start, -w * 4), "截图像素与彩色标靶不一致");
            }
        }
        finally { GlobalUnlock(dib); }
        var png = ReadBlock(RegisterClipboardFormat("PNG")) ?? throw new Failure("剪贴板没有 PNG 图片");
        using var stream = new MemoryStream(png, false);
        using var image = new Bitmap(stream);
        Require(image.Size == area.Size, "PNG 和 Windows 位图尺寸不一致");
        var decoded = image.LockBits(new Rectangle(Point.Empty, image.Size),
            System.Drawing.Imaging.ImageLockMode.ReadOnly, System.Drawing.Imaging.PixelFormat.Format32bppArgb);
        try
        {
            foreach (var screen in pattern.Screens)
            {
                var clip = Rectangle.Intersect(screen, area);
                if (clip.IsEmpty) continue;
                var first = decoded.Scan0 + (clip.Y - area.Y) * decoded.Stride + (clip.X - area.X) * 4;
                Require(pattern.Matches(clip, first, decoded.Stride), "PNG 像素与选区不一致");
            }
        }
        finally { image.UnlockBits(decoded); }
    });

    public async Task Restore()
    {
        if (!CanCopy || ownerFormat == 0) return;
        bool restored = false;
        await Locked(() =>
        {
            // Also restore if the test failed between pressing Copy and reading back the image.
            if (ReadBlock(ownerFormat) is not { Length: >= 4 } marker || BitConverter.ToUInt32(marker) != 0)
            {
                Require(Unchanged, "剪贴板已被其他操作更新，保留新内容");
                return;
            }
            Require(EmptyClipboard(), "未能移除测试图片");
            foreach (var id in original.Keys)
            {
                if (SetClipboardData(id, prepared[id]) != 0) prepared.Remove(id);
            }
            Require(prepared.Count == 0, "剪贴板存在未恢复的格式");
            restored = true;
        });
        if (!restored) return;
        await Locked(() =>
        {
            Require(Formats().Except(oleMetadata).Where(f => f != Bitmap).ToHashSet().SetEquals(original.Keys),
                "恢复后的剪贴板格式不一致");
            foreach (var (format, bytes) in original)
                Require(ReadBlock(format) is { } data && data.AsSpan().SequenceEqual(bytes),
                    "恢复后的剪贴板数据未能通过逐字节核对");
        });
        Console.WriteLine("PASS 已恢复剪贴板，原有可粘贴数据逐字节一致");
    }

    public void Dispose()
    {
        foreach (var block in prepared.Values) GlobalFree(block);
        foreach (var data in original.Values) Array.Clear(data);
    }
}
