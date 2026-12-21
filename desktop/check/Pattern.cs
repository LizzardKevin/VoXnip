using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using static VoXnip.Check.Native;

namespace VoXnip.Check;

internal sealed class Pattern : IDisposable
{
    public readonly Rectangle Desktop = SystemInformation.VirtualScreen;
    public readonly Rectangle[] Screens = Screen.AllScreens.Select(s => s.Bounds).ToArray();
    public readonly Bitmap Image;

    public static Rectangle Target(Rectangle screen) =>
        new(screen.Left + screen.Width / 2 - 105, screen.Top + screen.Height / 2 - 62, 211, 125);

    public Pattern()
    {
        Image = new Bitmap(Desktop.Width, Desktop.Height, PixelFormat.Format32bppRgb);
        using var paint = Graphics.FromImage(Image);
        paint.Clear(Color.FromArgb(30, 39, 52));
        paint.TranslateTransform(-Desktop.X, -Desktop.Y);
        foreach (var screen in Screens)
        {
            var r = Target(screen);
            paint.FillRectangle(Brushes.Coral, r);
            paint.FillRectangle(Brushes.MediumSeaGreen, r.X + 71, r.Y, 140, 125);
            paint.FillRectangle(Brushes.CornflowerBlue, r.X + 71, r.Y + 53, 140, 72);
            paint.FillRectangle(Brushes.Gold, r.X + 109, r.Y + 64, 19, 11);
        }
    }

    // Compare every physical pixel including the edges. Ignore the unused fourth byte of BI_RGB.
    public bool Matches(Rectangle region, nint firstRow, int stride)
    {
        region.Offset(-Desktop.X, -Desktop.Y);
        var reference = Image.LockBits(region, ImageLockMode.ReadOnly, PixelFormat.Format32bppRgb);
        try
        {
            int[] expected = new int[region.Width], actual = new int[region.Width];
            for (int y = 0; y < region.Height; y++)
            {
                Marshal.Copy(reference.Scan0 + y * reference.Stride, expected, 0, expected.Length);
                Marshal.Copy(firstRow + y * stride, actual, 0, actual.Length);
                for (int x = 0; x < expected.Length; x++)
                    if (((expected[x] ^ actual[x]) & 0xffffff) != 0) return false;
            }
            return true;
        }
        finally { Image.UnlockBits(reference); }
    }

    // Read back from the visible desktop, including layered windows, before allowing a full-screen copy.
    public bool Visible(Rectangle region)
    {
        using var actual = new Bitmap(region.Width, region.Height, PixelFormat.Format32bppRgb);
        using (var g = Graphics.FromImage(actual))
        {
            var source = GetDC(0);
            var dest = g.GetHdc();
            try
            {
                if (!BitBlt(dest, 0, 0, region.Width, region.Height, source, region.X, region.Y, 0x40cc0020))
                    return false;
            }
            finally { g.ReleaseHdc(dest); ReleaseDC(0, source); }
        }
        var pixels = actual.LockBits(new Rectangle(Point.Empty, region.Size), ImageLockMode.ReadOnly, PixelFormat.Format32bppRgb);
        try { return Matches(region, pixels.Scan0, pixels.Stride); }
        finally { actual.UnlockBits(pixels); }
    }

    public void Dispose() => Image.Dispose();
}
