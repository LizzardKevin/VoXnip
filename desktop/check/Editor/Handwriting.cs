using static VoXnip.Check.Native;

namespace VoXnip.Check;

internal sealed partial class Lab
{
    sealed partial class Editor
    {
        public async Task CheckHandwriting()
        {
            var mode = Environment.GetEnvironmentVariable("VOXNIP_TEST_INK") ?? "prompt";
            var expectedInk = mode is "prompt" or "auto";
            async Task Word(string expected, int x, int y, int width, string strokes)
            {
                await Key(Keys.P);
                foreach (var stroke in strokes.Split(';'))
                {
                    var vertices = stroke.Split(' ').Select(pair =>
                    {
                        var xy = pair.Split(',');
                        return At(x + int.Parse(xy[0]), y + int.Parse(xy[1]));
                    }).ToArray();
                    var path = new List<Point>();
                    foreach (var (a,b) in vertices.Zip(vertices.Skip(1)))
                    {
                        int count = 1 + Math.Max(Math.Abs(b.X-a.X),Math.Abs(b.Y-a.Y))/3;
                        for (var k = 1; k <= count; k++)
                            path.Add(new Point(a.X + (b.X-a.X)*k/count, a.Y + (b.Y-a.Y)*k/count));
                    }
                    await Drag(vertices[0], path.ToArray());
                }
                await Task.Delay(mode == "prompt" ? 1400 : 2100);
                Require(Processes("VoXnip.Handwriting", "voxnip-handwriting").Count == (expectedInk ? 1 : 0), "手写进程的运行状态不符合设置");
                Preview($"ink-{mode}-{x}-before");
                if (mode != "auto") await Key(Keys.F2);
                Preview($"ink-{mode}-{x}-after");
                if (expectedInk && expected == "123")
                {
                    await Key(Keys.LControlKey, Keys.Z);
                    VerifyInk(x+22,y+43,0xc4f678);
                    await Key(Keys.LControlKey, Keys.Y);
                }
                await Key(Keys.T);
                await Click(At(x+width/2,y+30));
                await Until(() => CurrentText() == (expectedInk ? expected : ""), $"{mode} · {expected} 未获得预期的可编辑文字", 1600);
                await Key(Keys.Escape);
                Console.WriteLine($"PASS {mode} · {expected} · 识别及重新编辑状态正确");
            }

            await Word("123", 124, 92, 119, "6,17 23,2 22,60;44,16 48,8 55,3 64,2 71,6 74,12 73,20 67,28 44,58 76,58;92,12 99,4 107,2 116,4 121,10 120,18 115,24 105,28 114,28 121,32 125,39 124,48 119,55 110,60 99,58 92,52");
            await Word("hello", 356, 196, 144, "5,2 6,56 7,34 14,24 23,21 29,23 33,30 34,55;47,41 74,38 73,29 67,22 59,21 51,26 47,35 48,48 55,56 65,57 75,52;89,1 90,55;104,3 104,56;134,22 123,24 116,35 117,47 125,56 139,56 147,48 149,35 144,26 135,22");
            await Word("中文", 620, 296, 117, "10,16 11,43;11,17 55,16 53,43;11,42 53,42;32,2 32,62;93,2 99,12;70,17 125,15;112,17 106,30 96,43 82,54 70,59;83,21 92,36 103,47 115,54 127,58");
            await Key(Keys.V);
            Preview($"ink-{mode}-final");
            await Key(Keys.Escape);
            await Until(() => !lab.IsOverlay(overlay), "退出笔迹测试失败");
            await Until(() => Processes("VoXnip.Handwriting", "voxnip-handwriting").Count == 0, "结束截图后仍有识别进程");
            Require(lab.clipboard.Unchanged,"手写编辑期间意外修改了剪贴板");
        }
    }
}
