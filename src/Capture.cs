using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;


namespace VoXnip;

internal sealed class Capture : Form
{
    internal Action<bool>? Selecting;
    readonly Bitmap frame;
    readonly FlowLayoutPanel bar = new()
    {
        AutoSize = true,
        AutoSizeMode = AutoSizeMode.GrowAndShrink,
        WrapContents = false,
        Padding = new Padding(5),
        BackColor = Color.FromArgb(27, 37, 49),
        Visible = false,
        Cursor = Cursors.Default
    };
    readonly TextBox note = new() { Width = 228, PlaceholderText = "补充文字或导入语音", Margin = new Padding(6, 6, 6, 0) };
    readonly List<(Point A, Point B, bool Arrow)> strokes = [];
    readonly CancellationTokenSource stop = new();
    readonly Button audio;
    readonly Button done;
    readonly Button draw;
    Point first, last;
    Rectangle region;
    bool dragging, marking, arrow = true, working, choosing;
    internal bool LostFocusToOtherApp { get; private set; }
    internal Bitmap? Result { get; private set; }
    internal string Note => note.Text.Trim();
    internal Capture()
    {
        var screen = SystemInformation.VirtualScreen;
        frame = new Bitmap(screen.Width, screen.Height, PixelFormat.Format24bppRgb);
        using (var g = Graphics.FromImage(frame)) g.CopyFromScreen(screen.Location, Point.Empty, screen.Size);
        Text = "VoXnip · 框选截图";
        FormBorderStyle = FormBorderStyle.None;
        StartPosition = FormStartPosition.Manual;
        AutoScaleMode = AutoScaleMode.None;
        Bounds = screen;
        DoubleBuffered = true;
        Cursor = Cursors.Cross;
        ShowInTaskbar = false;
        TopMost = true;
        KeyPreview = true;
        Font = new Font("Microsoft YaHei UI", 10);
        Controls.Add(bar);
        draw = Add("箭头", () => { arrow = !arrow; draw!.Text = arrow ? "箭头" : "矩形"; });
        Add("撤销", Undo);
        audio = Add("导入语音", Choose);
        bar.Controls.Add(note);
        Add("取消", Close);
        done = Add("完成", Finish);
        done.BackColor = Color.FromArgb(15, 109, 104);
        Deactivate += (_, _) => { if (!choosing && Result == null) LostFocusToOtherApp = true; };
    }

    Button Add(string label, Action action)
    {
        var b = new Button
        {
            Text = label,
            AutoSize = true,
            MinimumSize = new Size(58, 32),
            Size = new Size(58, 32),
            FlatStyle = FlatStyle.Flat,
            ForeColor = Color.White,
            Margin = new Padding(2),
            TabStop = false
        };
        b.FlatAppearance.BorderSize = 0;
        b.Click += (_, _) => action();
        bar.Controls.Add(b);
        return b;
    }

    void Choose()
    {
        using var file = new OpenFileDialog { Filter = "音频文件|*.wav;*.mp3;*.m4a;*.flac;*.ogg;*.aac;*.opus;*.wma|所有文件|*.*" };
        choosing = true; Selecting?.Invoke(false);
        var selected = file.ShowDialog(this);
        choosing = false; Selecting?.Invoke(true);
        if (selected == DialogResult.OK) _ = Import(file.FileName);
    }

    internal async Task Import(string file)
    {
        working = true;
        done.Enabled = audio.Enabled = false;
        audio.Text = "转写中";
        PositionBar();
        try
        {
            var text = await Speech.Transcribe(file, stop.Token);
            if (!IsDisposed) { note.AppendText((note.TextLength > 0 ? " " : "") + text); note.Focus(); }
        }
        catch (OperationCanceledException) { }
        catch (Exception e) when (e is IOException or System.ComponentModel.Win32Exception)
        {
            if (!IsDisposed) MessageBox.Show(this, e.Message, "无法转写");
        }
        finally
        {
            working = false;
            if (!IsDisposed)
            {
                done.Enabled = audio.Enabled = true;
                audio.Text = "导入语音";
                PositionBar();
            }
        }
    }

    void Undo()
    {
        if (strokes.Count > 0) strokes.RemoveAt(strokes.Count - 1);
        Invalidate();
    }
    static Rectangle Box(Point a, Point b) => Rectangle.FromLTRB(Math.Min(a.X, b.X), Math.Min(a.Y, b.Y),
        Math.Max(a.X, b.X), Math.Max(a.Y, b.Y));
    protected override void OnMouseDown(MouseEventArgs e)
    {
        if (e.Button == MouseButtons.Right) { Close(); return; }
        if (e.Button != MouseButtons.Left) return;
        if (e.Clicks == 2 && region.Contains(e.Location)) { Finish(); return; }
        if (!region.IsEmpty && !region.Contains(e.Location)) return;
        dragging = base.Capture = true;
        marking = !region.IsEmpty;
        first = last = e.Location;
        bar.Visible = false;
    }
    protected override void OnMouseMove(MouseEventArgs e)
    {
        if (!dragging) return;
        last = new Point(Math.Clamp(e.X, 0, Width), Math.Clamp(e.Y, 0, Height));
        if (!marking) region = Box(first, last);
        Invalidate();
    }
    protected override void OnMouseUp(MouseEventArgs e)
    {
        if (!dragging) return;
        OnMouseMove(e);
        dragging = base.Capture = false;
        if (marking && (Math.Abs(first.X - last.X) > 2 || Math.Abs(first.Y - last.Y) > 2))
            strokes.Add((first, last, arrow));
        if (region.Width < 3 || region.Height < 3) region = Rectangle.Empty;
        else PositionBar();
        Invalidate();
    }
    void PositionBar()
    {
        var monitor = Screen.FromPoint(PointToScreen(region.Location)).Bounds;
        monitor.Offset(-Left, -Top);
        var size = bar.GetPreferredSize(Size.Empty);
        int y = region.Bottom + 8;
        if (y + size.Height > monitor.Bottom) y = region.Top - size.Height - 8;
        bar.Location = new Point(Math.Max(monitor.Left, Math.Min(region.Left, monitor.Right - size.Width)),
            Math.Max(monitor.Top, y));
        bar.Visible = true;
    }

    protected override bool ProcessCmdKey(ref Message msg, Keys key)
    {
        if (key == Keys.Escape) { Close(); return true; }
        if (key == Keys.Enter || (key == (Keys.Control | Keys.C) && !note.Focused)) { Finish(); return true; }
        if (key == (Keys.Control | Keys.Z) && !note.Focused) { Undo(); return true; }
        return base.ProcessCmdKey(ref msg, key);
    }
    void Marks(Graphics g)
    {
        g.SmoothingMode = SmoothingMode.AntiAlias;
        using var cap = new AdjustableArrowCap(5, 6);
        using var pen = new Pen(Color.FromArgb(242, 63, 49), 3);
        using var line = new Pen(pen.Color, 3) { CustomEndCap = cap };
        void Draw(Point a, Point b, bool useArrow)
        {
            if (useArrow) g.DrawLine(line, a, b);
            else g.DrawRectangle(pen, Box(a, b));
        }
        foreach (var (a, b, kind) in strokes) Draw(a, b, kind);
        if (dragging && marking) Draw(first, last, arrow);
    }
    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.DrawImageUnscaled(frame, 0, 0);
        using var shade = new SolidBrush(Color.FromArgb(96, 0, 9, 20));
        g.ExcludeClip(region);
        g.FillRectangle(shade, ClientRectangle);
        g.ResetClip();
        if (region.IsEmpty)
        {
            var origin = PointToClient(Screen.FromPoint(Cursor.Position).Bounds.Location);
            g.DrawString("拖动框选，按 Esc 取消", Font, Brushes.White, origin.X + 24, origin.Y + 24);
            return;
        }
        using var border = new Pen(Color.Turquoise, 2);
        g.DrawRectangle(border, region);
        g.SetClip(region);
        Marks(g);
    }
    internal void Finish()
    {
        if (working || dragging || region.IsEmpty || Result != null) return;
        Result = frame.Clone(region, PixelFormat.Format24bppRgb);
        using (var g = Graphics.FromImage(Result)) { g.TranslateTransform(-region.X, -region.Y); Marks(g); }
        Close();
    }
    protected override void Dispose(bool disposing)
    {
        if (disposing && !IsDisposed) { stop.Cancel(); stop.Dispose(); frame.Dispose(); }
        base.Dispose(disposing);
    }
}
