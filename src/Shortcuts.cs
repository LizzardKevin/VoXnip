using System.ComponentModel;
using System.Runtime.InteropServices;

namespace VoXnip;

internal enum Chord { PrintScreen, WinShiftS, AltS, AltA, Cancel }

// Only consume the four screenshot chords. The callback runs on a dedicated
// message loop, never waiting on capture, accessibility or transcription.
internal sealed class Shortcuts : IDisposable
{
    private delegate nint Filter(int code, nint message, nint data);
    [DllImport("user32.dll", SetLastError = true)] static extern nint SetWindowsHookExW(int id, Filter callback, nint module, uint thread);
    [DllImport("user32.dll")] static extern bool UnhookWindowsHookEx(nint hook);
    [DllImport("user32.dll")] static extern nint CallNextHookEx(nint hook, int code, nint message, nint data);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(Keys key);
    [DllImport("kernel32.dll")] static extern nint GetModuleHandleW(nint name);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
    [DllImport("user32.dll")] static extern bool PostThreadMessageW(uint tid, int msg, nint w, nint l);
    [StructLayout(LayoutKind.Sequential, Size = 64)] private struct NativeMessage { }
    [DllImport("user32.dll")] static extern bool PeekMessageW(out NativeMessage message, nint hwnd, uint min, uint max, uint flags);
    [DllImport("user32.dll")] static extern nint GetForegroundWindow();
    private readonly Thread pump;
    private readonly Action<Chord, nint> notify;
    private readonly Filter filter;
    private readonly ManualResetEventSlim ready = new();
    private uint tid;
    private int error;
    internal volatile bool Selecting;
    private readonly HashSet<Keys> held = new();

    public Shortcuts(Action<Chord, nint> notify)
    {
        this.notify = notify;
        filter = Handle;
        pump = new Thread(Run) { IsBackground = true, Name = "Screenshot shortcuts" };
        pump.Start();
        ready.Wait();
        if (error != 0) throw new Win32Exception(error);
    }

    private void Run()
    {
        tid = GetCurrentThreadId();
        PeekMessageW(out _, 0, 0, 0, 0);
        var hook = SetWindowsHookExW(13, filter, GetModuleHandleW(0), 0);
        if (hook == 0) error = Marshal.GetLastWin32Error();
        ready.Set();
        if (hook == 0) return;
        try { Application.Run(); }
        finally { UnhookWindowsHookEx(hook); }
    }

    internal static bool Down(Keys k) => GetAsyncKeyState(k) < 0;
    internal static Chord? Match(Keys key, bool alt, bool win, bool shift, bool ctrl) =>
        (key, alt, win, shift, ctrl) switch
        {
            (Keys.PrintScreen, false, false, false, false) => Chord.PrintScreen,
            (Keys.S, false, true, true, false) => Chord.WinShiftS,
            (Keys.S, true, false, false, false) => Chord.AltS,
            (Keys.A, true, false, false, false) => Chord.AltA,
            _ => null
        };

    private nint Handle(int code, nint message, nint data)
    {
        if (code == 0 && (Keys)Marshal.ReadInt32(data) is Keys.PrintScreen or Keys.S or Keys.A or Keys.Escape)
        {
            var key = (Keys)Marshal.ReadInt32(data);
            var up = message == 0x101 || message == 0x105;
            if (held.Contains(key))
            {
                if (up) held.Remove(key);
                return 1;
            }
            var chord = key == Keys.Escape && Selecting ? Chord.Cancel : Match(key, Down(Keys.Menu), Down(Keys.LWin) || Down(Keys.RWin),
                Down(Keys.ShiftKey), Down(Keys.ControlKey));
            if (chord.HasValue && (!up || key == Keys.PrintScreen))
            {
                if (!up) held.Add(key);
                notify(chord.Value, GetForegroundWindow());
                return 1;
            }
        }
        return CallNextHookEx(0, code, message, data);
    }

    public void Dispose()
    {
        PostThreadMessageW(tid, 0x12, 0, 0);
        pump.Join();
        ready.Dispose();
    }
}
