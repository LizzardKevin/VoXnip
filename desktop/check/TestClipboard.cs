using System.Runtime.InteropServices;
using static VoXnip.Check.Lab;

namespace VoXnip.Check;

internal sealed class TestClipboard(nint window) : IDisposable
{
    [DllImport("user32.dll")] static extern bool OpenClipboard(nint owner);
    [DllImport("user32.dll")] static extern bool CloseClipboard();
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
        RegisterClipboardFormat("Chromium internal source RFH token"),
        RegisterClipboardFormat("Chromium internal source URL")
    ];
    static readonly string[] ImageFormats = [
        "application/x-capturer-status", "WeChatScreenshotFormat", "image/png", "image/bmp",
        "image/jpeg", "image/jpg", "image/pbm", "image/pgm", "image/ppm", "image/webp", "image/xbm", "image/xpm"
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
