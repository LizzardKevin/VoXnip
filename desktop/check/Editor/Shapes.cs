using static VoXnip.Check.Native;

namespace VoXnip.Check;

internal sealed partial class Lab
{
    sealed partial class Editor
    {
        public async Task CheckShapes()
        {
            // Shape creation and editing of an existing object.
            await Key(Keys.R);
            await Drag(At(63, 90), At(411, 290));
            VerifyInk(214, 90, 0xc4f678);
            await Key(Keys.O);
            await Drag(At(472, 105), At(696, 272));
            VerifyInk(584, 105, 0xc4f678);
            await Key(Keys.A);
            await Drag(At(105, 360), At(306, 360));
            VerifyInk(190, 360, 0xc4f678);
            await Key(Keys.V);
            await Click(At(190, 360));
            Preview("shapes-01-selected");
            await Click(At(319, 540));
            VerifyInk(190, 360, 0xf86c6c);
            await Drag(At(190, 360), At(230, 385));
            Preview("shapes-02-moved");
            VerifyInk(230, 385, 0xf86c6c);
            await Key(Keys.Delete);
            await Key(Keys.LControlKey, Keys.Z);
            VerifyInk(230, 385, 0xf86c6c);
            Console.WriteLine("PASS 矩形、椭圆和箭头，选中后改色、移动和删除均可撤销");

            // Finish a polyline by Enter. Its key-up cannot close the capture.
            await Key(Keys.A);
            await Click(At(378, 490), true);
            await Click(At(420, 624));
            await Click(At(120, 212));
            await Click(At(230, 212));
            await Click(At(319, 231));
            await Key(Keys.Back);
            await Click(At(230, 138));
            await Click(At(350, 138));
            await Key(Keys.Enter);
            Preview("shapes-03-polyline");
            VerifyInk(230, 170, 0xc4f678);
            await Key(Keys.V);
            await Click(At(230, 170));
            await Drag(At(230, 138), At(230, 158));
            VerifyInk(230, 174, 0xc4f678);
            await Key(Keys.LControlKey, Keys.Z);
            await Key(Keys.LControlKey, Keys.LShiftKey, Keys.Z);
            VerifyInk(230, 174, 0xc4f678);
            Console.WriteLine("PASS 折线增删落点、回车结束、拖动顶点、重做");

            // Redaction covers old ink. The pipette sees the composed value.
            await Key(Keys.M);
            await Hold(At(175, 330), At(305, 432), 1170);
            Preview("shapes-04-redacted");
            using var masked = Read(new Rectangle(At(228, 385), new Size(1, 1)));
            var after = masked.GetPixel(0, 0).ToArgb() & 0xffffff;
            Require(after != 0xf86c6c, "马赛克未遮挡旧的箭头");
            await Key(Keys.LControlKey, Keys.Z);
            VerifyInk(228, 385, 0xf86c6c);
            await Key(Keys.LControlKey, Keys.Y);
            await Key(Keys.P);
            await Click(At(569, 540));
            await Click(At(228, 385));
            await Drag(At(414, 334), At(641, 334));
            Preview("shapes-05-sampled");
            VerifyInk(531, 334, after);
            Require(lab.clipboard.Unchanged, "吸色用作笔色不应写入剪贴板");
            Console.WriteLine("PASS 长按启动矩形马赛克，遮挡原笔迹，吸色仅取遮挡后颜色");

            await Key(Keys.V);
            await Key(Keys.Left);
            await Key(Keys.LControlKey, Keys.Z);
            lab.Pointer(overlay, At(110, 210), At(110, 210));
            await Task.Delay(160);
            Preview("shapes-06-guides");
            await Key(Keys.LControlKey, Keys.S);
            var root = ExportFolder;
            await Until(() => Directory.Exists(root) && Directory.EnumerateFiles(root, "*.png").Any(), "形状测试未保存");
            using var output = new Bitmap(Directory.EnumerateFiles(root, "*.png").OrderByDescending(File.GetLastWriteTimeUtc).First());
            Require(output.Size == area.Size && (output.GetPixel(228, 385).ToArgb() & 0xffffff) == after, "导出遮挡区域像素不一致");
            Require(output.GetPixel(110, 10).ToArgb() == lab.pattern.Image.GetPixel(area.Left + 110 - lab.pattern.Desktop.X, area.Top + 10 - lab.pattern.Desktop.Y).ToArgb(), "选区辅助线进入导出图片");
            Console.WriteLine("PASS 选区按物理像素微调，工具栏和操作提示不进入成图");
        }

        public async Task CheckPin()
        {
            await Key(Keys.P);
            await Click(At(405, 540));
            await Drag(At(92, 80), At(220, 80));
            VerifyInk(154, 80, 0xf86c6c);
            var inside = At(400, 210);
            await Click(At(760, 490));
            await Until(() => lab.IsPin(WindowFromPoint(inside)), "没有弹出贴图");
            var pinned = WindowFromPoint(inside);
            async Task ActivatePin()
            {
                lab.Pointer(pinned, inside, inside, Input.Mouse(2), Input.Mouse(4));
                await Until(() => GetForegroundWindow() == pinned, "贴图未获得焦点");
                await Task.Delay(120);
            }
            async Task PinKey(params Keys[] chord)
            {
                Require(GetForegroundWindow() == pinned && lab.IsPin(pinned), "当前不是测试贴图");
                lab.Press(pinned, chord);
                await Task.Delay(160);
            }
            await ActivatePin();
            await PinKey(Keys.E);
            await Until(() => lab.IsOverlay(WindowFromPoint(inside)), "按 E 未重新打开贴图编辑器");
            overlay = WindowFromPoint(inside);
            await Task.Delay(200);
            VerifyInk(154, 80, 0xf86c6c);
            await Key(Keys.P);
            await Drag(At(210, 230), At(358, 230));
            VerifyInk(260, 230, 0xc4f678);
            Preview("pin-01-edit");
            await Key(Keys.Enter);
            await Until(() => WindowFromPoint(inside) == pinned, "编辑完成未返回原贴图");
            await ActivatePin();
            await PinKey(Keys.LControlKey, Keys.Z);
            await PinKey(Keys.LControlKey, Keys.LShiftKey, Keys.Z);
            GetWindowRect(pinned, out var beforeZoom);
            lab.Pointer(pinned, inside, inside, Input.Mouse(0x0800, 120));
            await Task.Delay(200);
            GetWindowRect(pinned, out var afterZoom);
            Require(afterZoom.right - afterZoom.left > beforeZoom.right - beforeZoom.left, "滚轮未放大贴图");
            await PinKey(Keys.LControlKey, Keys.S);
            var folder = ExportFolder;
            await Until(() => Directory.Exists(folder) && Directory.EnumerateFiles(folder, "*.png").Any(), "贴图没有保存到文件");
            var file = Directory.EnumerateFiles(folder, "*.png").OrderByDescending(File.GetLastWriteTimeUtc).First();
            using var bitmap = new Bitmap(file);
            Require(bitmap.Size == area.Size, "已缩放的贴图没有按原始像素保存");
            Require((bitmap.GetPixel(154, 80).ToArgb() & 0xffffff) == 0xf86c6c &&
                (bitmap.GetPixel(260, 230).ToArgb() & 0xffffff) == 0xc4f678, "贴图编辑和撤销重做丢失标注");
            if (lab.clipboard.CanCopy)
            {
                await PinKey(Keys.LControlKey, Keys.C);
                await Until(() => !lab.clipboard.Unchanged, "贴图未复制");
                await lab.clipboard.VerifySaved(file);
            }
            await PinKey(Keys.Escape);
            await Until(() => !lab.IsPin(pinned), "贴图未关闭");
            Console.WriteLine("PASS 贴图继续编辑、撤销、重做、缩放、原尺寸保存和复制");
        }

    }
}
