using static VoXnip.Check.Native;

namespace VoXnip.Check;

internal sealed partial class Lab
{
    // The receiver is an isolated offline composer, initially containing a draft.
    async Task CheckAgent(Rectangle screen)
    {
        var file = Environment.GetEnvironmentVariable("VOXNIP_TEST_AUDIO");
        Require(DeviceDpi == 96 && screen.Width >= 1800 && screen.Height >= 940 && File.Exists(file),
            "需要 100% 缩放的 1800 × 940 以上屏幕和离线样音");
        var area = new Rectangle(screen.Right - 1065, screen.Top + 140, 940, 460);
        var scene = Rectangle.Inflate(area, 22, 28);
        scene.Height += 278;
        Require(pattern.Visible(scene), "标靶被覆盖");
        using var request = StartApp("--capture");
        await Until(() => request.HasExited && IsOverlay(WindowFromPoint(area.Location)), "无法进入编辑器");
        var overlay = WindowFromPoint(area.Location);
        var dir = Directory.CreateDirectory(Path.Combine(Path.GetDirectoryName(exe)!, "previews"));
        var editor = new Editor(this, overlay, area, scene, dir.FullName);
        await Task.Delay(200);
        await editor.SelectArea();
        await editor.PrepareDraft(new FileInfo(file!));
        await Until(() => !IsOverlay(overlay) && GetForegroundWindow() == browserWindow && !clipboard.Unchanged,
            "图文没有回到测试草稿", 8000);
        await clipboard.VerifyAgent();
        await Task.Delay(680);
    }

    sealed partial class Editor
    {
        public async Task PrepareDraft(FileInfo audio)
        {
            await Key(Keys.T);
            await Click(At(103, 92));
            await Text("按钮右移16px");
            await Key(Keys.Escape);
            await Click(At(106, 252));
            await Text("文字改为24px");
            await Key(Keys.Escape);
            await Key(Keys.V);
            var microphone = At(630, 490);
            await Click(microphone);
            await Task.Delay(checked((int)(audio.Length / 64)) + 460);
            await Click(microphone);
            await Until(() => CurrentText()?.Contains("蓝色") == true, "未收到本地转写", 12000);
            await Until(() => Processes("voxnip-qwen").Count > 0, "未启动本地 Agent", 15000);
            await Task.Delay(11500);
            Preview("agent-voice");
            await Key(Keys.Escape);
            await Click(microphone, true);
            for (int i = 0; i < 3; i++) await Key(Keys.Down);
            await Key(Keys.Enter);
            await Task.Delay(650);
            Preview("agent-review");
            await Click(At(221, 540));
            await Task.Delay(1600);
            Preview("agent-draft");
            await Until(() => CurrentText()?.Contains("2.") == true, "没有整理为两项清单", 30000);
            var draft = CurrentText();
            await Key(Keys.LControlKey, Keys.Z);
            await Until(() => CurrentText() is string value && value.Contains("16px") && !value.Contains("2."), "撤销整理未恢复原文");
            Preview("agent-undo");
            await Key(Keys.LControlKey, Keys.Y);
            await Until(() => CurrentText() == draft, "重做整理丢失内容");
            Preview("agent-redo");
            await Key(Keys.Escape);
            // Use the one-capture "image and text only" choice. The default
            // assistant mode includes a video, covered by the replay suite.
            await Click(At(198, 490), true);
            Preview("agent-replay-options");
            await Click(At(263, 610));
            Preview("agent-confirm");
            await Click(At(888,490));
        }
    }
}
