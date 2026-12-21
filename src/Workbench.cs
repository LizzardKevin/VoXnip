using System.Runtime.InteropServices;

namespace VoXnip;

internal sealed class Workbench : Form
{
    private readonly RichTextBox draft = new()
    {
        Dock = DockStyle.Fill,
        BorderStyle = BorderStyle.None,
        DetectUrls = false,
        Font = new Font("Microsoft YaHei UI", 11),
        AccessibleName = "图文草稿"
    };
    private readonly Label status = new()
    {
        Dock = DockStyle.Bottom,
        Height = 42,
        TextAlign = ContentAlignment.MiddleLeft,
        Text = "光标位于草稿框时可直接试贴。关闭窗口后恢复原快捷键。"
    };
    private readonly Button copyImage, copyNote;
    private Bitmap? previous;
    private string lastNote = "";
    private Shortcuts? keys;
    private bool active;
    private Capture? current;
    internal RichTextBox Draft => draft;
    internal string Status => status.Text;
    public Workbench()
    {
        Text = "VoXnip · 本机验证";
        StartPosition = FormStartPosition.CenterScreen;
        Font = new Font("Microsoft YaHei UI", 10);
        BackColor = Color.FromArgb(241, 245, 247);
        ForeColor = Color.FromArgb(23, 46, 60);
        ClientSize = new Size(710, 460);
        MinimumSize = new Size(630, 380);
        Padding = new Padding(24, 18, 24, 14);
        var head = new Label
        {
            Text = "截图草稿",
            Dock = DockStyle.Top,
            Height = 48,
            Font = new Font(Font.FontFamily, 18, FontStyle.Bold)
        };
        var help = new Label { Dock = DockStyle.Top, Height = 48, Text = "Print Screen      Win + Shift + S      Alt + S      Alt + A\r\n框选后可以画箭头、加文字或导入语音，按回车完成。" };
        var editor = new Panel { Dock = DockStyle.Fill, Padding = new Padding(14), BackColor = Color.White };
        editor.Controls.Add(draft);
        var actions = new FlowLayoutPanel { Dock = DockStyle.Bottom, Height = 46, Padding = new Padding(0, 8, 0, 0) };
        Button Add(string caption, Action fn)
        {
            var b = new Button
            {
                AutoSize = true,
                FlatStyle = FlatStyle.Flat,
                Text = caption,
                Margin = new Padding(0, 0, 8, 0),
                Padding = new Padding(6, 1, 6, 1),
                BackColor = Color.White
            };
            b.FlatAppearance.BorderSize = 0;
            b.Click += (_, _) => fn();
            actions.Controls.Add(b);
            return b;
        }
        var start = Add("框选截图", () => { draft.Focus(); StartCapture(Handle); });
        start.BackColor = Color.FromArgb(15, 109, 104);
        start.ForeColor = Color.White;
        copyImage = Add("复制上张图片", () => CopyAgain(false));
        copyNote = Add("复制上段文字", () => CopyAgain(true));
        copyImage.Enabled = copyNote.Enabled = false;
        Controls.AddRange([editor, actions, status, help, head]);
        Shown += (_, _) =>
        {
            draft.Focus();
            keys = new Shortcuts((chord, origin) =>
            {
                if (IsHandleCreated && !Disposing) BeginInvoke(() => { if (chord == Chord.Cancel) current?.Close(); else StartCapture(origin); });
            });
        };
        FormClosing += (_, _) => { keys?.Dispose(); keys = null; previous?.Dispose(); };
    }
    void CopyAgain(bool text)
    {
        try
        {
            if (text) Clipboard.SetText(lastNote);
            else if (previous != null) Target.Publish(previous, "");
            status.Text = text ? "文字已复制。" : "图片已复制。";
        }
        catch (ExternalException) { status.Text = "剪贴板正被占用，请重新复制。"; }
    }

    void StartCapture(nint origin)
    {
        if (active || Disposing || origin != Target.GetForegroundWindow()) return;
        active = true;
        try
        {
            var target = Target.Remember(origin, starting: true);
            var capture = current = new Capture();
            capture.Selecting = flag => { if (keys != null) keys.Selecting = flag; };
            capture.Selecting(true);
            capture.FormClosed += (_, _) =>
            {
                capture.Selecting(false); current = null;
                if (capture.Result == null) { active = false; return; }
                var photo = capture.Result;
                var note = capture.Note;
                var paste = capture.LostFocusToOtherApp ? null : target;
                BeginInvoke(() => Deliver(photo, note, paste));
            };
            capture.Show();
            capture.Activate();
        }
        catch (Exception ex) when (ex is System.ComponentModel.Win32Exception or ExternalException or ArgumentException)
        {
            if (keys != null) keys.Selecting = false;
            current?.Dispose(); current = null;
            active = false;
            status.Text = "当前屏幕无法截图，请回到正常桌面。";
        }
    }
    async void Deliver(Bitmap image, string note, Target? target)
    {
        previous?.Dispose();
        previous = image;
        lastNote = note;
        copyImage.Enabled = true;
        copyNote.Enabled = note.Length > 0;
        try
        {
            var stamp = Target.Publish(image, note);
            if (target != null && await target.Paste(stamp, note.Length > 0))
                status.Text = "已向原输入框请求粘贴，未发送。";
            else status.Text = "已复制。未确认原输入框能接收图片，可手动粘贴。";
        }
        catch (Exception ex) when (ex is ExternalException or InvalidOperationException or System.ComponentModel.Win32Exception)
        { status.Text = "写入未完成，可用下方按钮重新复制。"; }
        finally { active = false; }
    }
}
