namespace VoXnip;
internal static class Program
{
    [STAThread]
    static void Main()
    {
        ApplicationConfiguration.Initialize();
        using var single = new Mutex(true, @"Local\VoXnip.Probe", out var first);
        if (!first) return;
        Application.Run(new Workbench());
    }
}
