using System.Runtime.InteropServices;
using System.Text;

namespace VoXnip.Check;

internal static class Native
{
    [DllImport("user32.dll", SetLastError = true)] internal static extern bool RegisterHotKey(nint window, int id, uint modifiers, uint key);
    [DllImport("user32.dll")] internal static extern bool UnregisterHotKey(nint window, int id);
    [DllImport("user32.dll")] internal static extern nint GetForegroundWindow();
    [DllImport("user32.dll")] internal static extern nint GetWindow(nint hwnd, uint command);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    internal static extern nint FindWindowEx(nint owner, nint after, string windowClass, string? title);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageTimeoutW")]
    internal static extern nint ReadText(nint child, uint msg, nuint size, StringBuilder text, uint flags, uint timeout, out nuint result);
    [StructLayout(LayoutKind.Sequential)]
    internal struct Bounds { public int left, top, right, bottom; }
    [DllImport("user32.dll")] internal static extern bool GetWindowRect(nint window, out Bounds rect);
    [DllImport("user32.dll")] internal static extern int GetDpiForWindow(nint window);
    [DllImport("user32.dll")] internal static extern bool SetForegroundWindow(nint window);
    [DllImport("user32.dll")] internal static extern bool SetWindowPos(nint window, nint after, int x, int y, int w, int h, uint flags);
    [DllImport("user32.dll")] internal static extern nint WindowFromPoint(Point p);
    [DllImport("user32.dll")] internal static extern uint GetWindowThreadProcessId(nint window, out uint pid);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] internal static extern int GetClassName(nint window, StringBuilder name, int size);
    [DllImport("user32.dll")] internal static extern short GetAsyncKeyState(Keys key);
    [DllImport("user32.dll")] internal static extern uint SendInput(uint count, Input[] inputs, int size);
    [DllImport("user32.dll")] internal static extern nint GetDC(nint window);
    [DllImport("gdi32.dll")] internal static extern uint GetPixel(nint dc, int x, int y);
    [DllImport("user32.dll")] internal static extern int ReleaseDC(nint window, nint dc);
    [DllImport("gdi32.dll")] internal static extern bool BitBlt(nint dc, int x, int y, int width, int height, nint source, int sx, int sy, uint operation);

    internal delegate void WinEvent(nint hook, uint evt, nint window, int obj, int child, uint thread, uint time);
    [DllImport("user32.dll")] internal static extern nint SetWinEventHook(uint first, uint last, nint module, WinEvent callback, uint pid, uint thread, uint flags);
    [DllImport("user32.dll")] internal static extern bool UnhookWinEvent(nint hook);

    [StructLayout(LayoutKind.Sequential)]
    internal struct Input
    {
        public uint type;
        public Payload data;

        public static Input Key(Keys key, bool up) => new()
        {
            type = 1,
            data = new Payload { key = (ushort)key, keyFlags = (up ? 2u : 0) | (key is Keys.LWin or Keys.PrintScreen ? 1u : 0) }
        };

        public static Input Mouse(uint flags, uint button = 0) =>
            new() { data = new Payload { mouseFlags = flags, mouseData = button } };

        public static Input Unicode(char unit, bool up) => new()
        {
            type = 1,
            data = new Payload { scan = unit, keyFlags = up ? 6u : 4u }
        };

        public static Input Move(Point p, Rectangle desktop, bool coalesce = false)
        {
            // Absolute SendInput coordinates represent 65,536 bins across the virtual desktop.
            static int Center(int pixel, int extent) => (int)((pixel * 65536L + 32768) / extent);
            var input = Mouse(coalesce ? 0xC001u : 0xE001u); // MOVE | ABSOLUTE | VIRTUALDESK, optional MOVE_NOCOALESCE
            input.data.x = Center(p.X - desktop.X, desktop.Width);
            input.data.y = Center(p.Y - desktop.Y, desktop.Height);
            return input;
        }
    }

    [StructLayout(LayoutKind.Explicit)]
    internal struct Payload
    {
        [FieldOffset(0)] public ushort key;
        [FieldOffset(2)] public ushort scan;
        [FieldOffset(4)] public uint keyFlags;
        [FieldOffset(0)] public int x;
        [FieldOffset(4)] public int y;
        [FieldOffset(8)] public uint mouseData;
        [FieldOffset(12)] public uint mouseFlags;
        [FieldOffset(0)] public MouseLayout mouse;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct MouseLayout
    {
        public int x, y;
        public uint data, flags, time;
        public nuint extra;
    }
}
