using static VoXnip.Check.Native;

namespace VoXnip.Check;

internal sealed partial class Lab
{
    sealed partial class Editor
    {
        public async Task CheckCompact()
        {
            Require(Environment.GetEnvironmentVariable("VOXNIP_REAL_AGENT") == "1", "精简测试需要独立的 Agent 验收环境");
            const string original = "嗯，我想说的是，请把左边这个按钮往右移动 10px，别改颜色。";
            await Key(Keys.T);
            await Drag(At(125, 140), At(654, 256));
            await Text(original);
            await Task.Delay(4300);
            Preview("compact-01-initial");
            var compact = At(672, 540);
            await Key(Keys.LShiftKey, Keys.Left);
            await Click(compact);
            await Until(() => CurrentText() is string text && text.Length < original.Length &&
                text.Contains("10px") && text.Contains("右") && text.Contains("颜色"), "精简按钮未应用短句", 45000);
            Preview("compact-02-result");
            await Key(Keys.LControlKey, Keys.Z);
            await Until(() => CurrentText() == original, "精简后撤销没有恢复完整原文");

            await Click(At(760, 540));
            await Until(() => CurrentText() is string text && text.Contains("10px") &&
                text.Contains("right", StringComparison.OrdinalIgnoreCase), "未收到保留单位和方向的翻译", 9000);
            Preview("agent-translate");
            await Key(Keys.LControlKey, Keys.Z);
            await Until(() => CurrentText() == original, "翻译撤销失败");
            await CheckPassage(compact);
            await Key(Keys.LControlKey, Keys.A);
            await Text("请把按扭改成蓝色。");
            await Click(At(730, 540));
            await Until(() => CurrentText()?.Contains("按钮") == true, "未纠正合成错别字", 8000);
            await Key(Keys.Escape);
            await Drag(At(202, 296), At(316, 330));
            const string crowded = "麻烦把这一个按钮的宽度调整为16px，颜色不要改";
            await Text(crowded);
            await Task.Delay(450);
            Preview("agent-fit-before");
            await Click(At(790, 540));
            await Task.Delay(950);
            Preview("agent-fit-after");
            await Until(() => CurrentText() is string output && output.Length < crowded.Length &&
                output.Contains("16px") && output.Contains("色"), "密集文本未适配到可读字号", 6000);
            await Key(Keys.LControlKey, Keys.Z);
            await Until(() => CurrentText() == crowded, "适配撤销失败");
            await Key(Keys.Escape);
            await Key(Keys.Escape);
            Console.WriteLine("PASS 真实千问精简、纠错、翻译、适配文本框与撤销");
        }

        async Task CheckPassage(Point compact)
        {
            const string sample = "第三次考察的开始时间是在2021年的冬天，在那个冬天，考察队员们从城市出发，决定前往山中寻找一处古老村庄的遗址。十二名考察队员在山脚下扎营，首先用一段时间来整理各自的行装，然后按照原先已经计划好的路线，沿着小河一路向北前进。就在这个时候，持续不断的雨水几乎淹没了整条山路。考察队员们经过商量之后决定返回营地，等到天气转晴之后再出发。最后，他们在河流上游找到了遗址，完成记录后全部平安返回。";
            var original = Environment.GetEnvironmentVariable("VOXNIP_TEST_PASSAGE") ?? sample;
            await Key(Keys.LControlKey, Keys.A);
            await Text(original);
            Require(CurrentText() == original, "长文未完整写入测试文本框");
            // Only select the last character. CurrentText also checks that the overlay keeps focus.
            await Key(Keys.LShiftKey, Keys.Left);
            await Click(compact);
            await Until(() => CurrentText() is string value && value != original, "长文未直接替换整框", 35000);
            var result = CurrentText()!;
            Require(result.Length > 0 && result.Length < original.Length - 1, "未精简整框文字");
            if (original == sample)
                Require(result.Contains("2021") && result.Contains("几乎") && result.Contains("十二"),
                    "精简未保留原文年份、数量和限制");
            await Key(Keys.LControlKey, Keys.Z);
            await Until(() => CurrentText() == original, "长文精简后一次撤销未恢复原文");
            await Key(Keys.LControlKey, Keys.Y);
            await Until(() => CurrentText() == result, "重做没有恢复整框精简结果");
            await Key(Keys.LControlKey, Keys.Z);
            await Until(() => CurrentText() == original, "重做后无法再次撤销精简");
            Console.WriteLine($"PASS 整框长文 {original.Length} → {result.Length} 字符，直接替换、撤销和重做");
        }

        void RequireInk(Rectangle area, int color, string message)
        {
            using var pixels = Read(area);
            int found = 0;
            for (var y = 0; y < pixels.Height; y++)
                for (var x = 0; x < pixels.Width; x++)
                    if ((pixels.GetPixel(x,y).ToArgb() & 0xffffff) == color && ++found == 50) return;
            throw new Failure(message);
        }

        void CheckGroupColors(int circle)
        {
            RequireInk(new Rectangle(At(166,122),new Size(28,28)),0xc4f678,"上一组序号颜色被修改");
            RequireInk(new Rectangle(At(204,127),new Size(282,84)),0xc4f678,"上一组序号文字颜色被修改");
            RequireInk(new Rectangle(At(635,275),new Size(230,125)),circle,"圈线没有采用对应的颜色");
            RequireInk(new Rectangle(At(239,267),new Size(338,112)),circle,"圈旁的文字没有随圈线改色");
        }

        public async Task CheckVoice()
        {
            var duration = checked((int)(new FileInfo(Environment.GetEnvironmentVariable("VOXNIP_TEST_AUDIO")!).Length / 64));
            await Key(Keys.N);
            var number = At(522, 490);
            await Hold(number, number, 585);
            Preview("voice-01-group");
            await Click(new Point(number.X + 66, number.Y + 168));
            await Hold(At(180, 136), At(180, 136), duration + 550, () => Preview("voice-01-held"));
            await Until(() => CurrentText()?.Contains("按钮") == true, "样音未转成标号旁的文字", 10000);
            var transcript = CurrentText()!;
            Require(transcript.Contains("蓝色") && transcript.Contains("文字"), "语音结果不完整");
            Preview("voice-02-number");
            await Key(Keys.LControlKey, Keys.Z);
            Require(CurrentText() == "", "未能撤销整次转写");
            await Key(Keys.LControlKey, Keys.LShiftKey, Keys.Z);
            Require(CurrentText() == transcript, "Ctrl+Shift+Z 未恢复原始转写");
            await Key(Keys.LControlKey, Keys.Z);
            await Key(Keys.LControlKey, Keys.Y);
            Require(CurrentText() == transcript, "Ctrl+Y 未恢复原始转写");
            await Text(" 已校对");
            Require(CurrentText() == transcript + " 已校对", "转写后的内容无法接着编辑");
            Preview("voice-02-edited");
            await Key(Keys.Escape);
            await Key(Keys.P);
            var brush = At(414, 490);
            await Click(brush, true);
            await Click(new Point(brush.X + 66, brush.Y + 168));
            await Drag(At(610, 310), At(728, 280), At(872, 310), At(813, 396), At(679, 392));
            await Task.Delay(1550);
            Preview("voice-03-recording");
            await Task.Delay(Math.Max(0, duration - 1550));
            await Key(Keys.Enter);
            await Until(() => CurrentText()?.Contains("按钮") == true, "圈注未收到转写结果", 10000);
            CheckGroupColors(0xf86c6c);
            Preview("voice-04-loop");
            await Click(At(491,540));
            CheckGroupColors(0x71a6f9);
            await Key(Keys.LControlKey,Keys.Z);
            CheckGroupColors(0xf86c6c);
            await Key(Keys.LControlKey,Keys.Y);
            CheckGroupColors(0x71a6f9);
            Console.WriteLine("PASS 序号和圈注换色，文字随圈线改色、撤销和重做，保留前一组的颜色");
            await Key(Keys.Escape);

            var microphone = At(630, 490);
            await Click(microphone);
            await Task.Delay(duration + 250);
            await Click(microphone);
            await Until(() => CurrentText()?.Contains("按钮") == true, "整图说明没有收到样音", 10000);
            var note = CurrentText()!;
            await Text("，兼顾浅色背景");
            await Key(Keys.Enter);
            await Text("保留原来的圆角。");
            var edited = CurrentText();
            Require(edited == note + "，兼顾浅色背景\r\n保留原来的圆角。", "整图说明未保留录音和分行");
            Preview("voice-05-caption");
            await Key(Keys.Escape);
            await Click(microphone, true);
            Preview("voice-06-menu");
            await Key(Keys.Down);
            await Key(Keys.Down);
            await Key(Keys.Down);
            await Key(Keys.Enter);
            Require(CurrentText() == null, "预览不得创建图片标注");
            Preview("voice-07-preview");
            await Key(Keys.Escape);
            await Click(microphone, true);
            await Key(Keys.Down);
            await Key(Keys.Enter);
            Require(CurrentText() == edited, "从语音菜单继续编辑时整图说明丢失");
            await Key(Keys.Escape);
            Console.WriteLine("PASS 整图语音开始、停止、追加打字、回车换行、预览和继续修改");
            if (Environment.GetEnvironmentVariable("VOXNIP_TEST_WAV") is string path)
            {
                Require(Path.IsPathFullyQualified(path) && File.Exists(path) && Path.GetExtension(path) == ".wav", "请选择测试 WAV");
                await Click(microphone, true);
                await Key(Keys.Down);
                await Key(Keys.Down);
                await Key(Keys.Enter);
                await Until(() => lab.OwnWindow(GetForegroundWindow(), "#32770"), "未打开音频选择框");
                await Task.Delay(380);
                var dialog = GetForegroundWindow();
                lab.Send(dialog, [..path.SelectMany(c => new[]{Input.Unicode(c,false),Input.Unicode(c,true)})]);
                await Task.Delay(210);
                lab.Press(dialog,Keys.Enter);
                await Until(() => GetForegroundWindow() == overlay, "未回到语音编辑器");
                await Until(() => CurrentText()?.Contains(edited + "\r\n请") == true, "导入音频没有追加到说明", 10000);
                await Key(Keys.LControlKey,Keys.Z);
                Require(CurrentText() == edited, "撤销导入没有还原原说明");
                await Key(Keys.Escape);
                Console.WriteLine("PASS 通过原生文件选择框导入 WAV，追加转写和撤销保留原说明");
            }
            await Key(Keys.V);
            var play = At(234,490);
            await Click(play);
            await Task.Delay(1390);
            Preview("motion-01-playing");
            await Key(Keys.Escape);
            Require(lab.IsOverlay(overlay), "停止回放不能退出截图");
            await Click(play,true);
            Preview("motion-02-menu");
            await Key(Keys.Down);
            await Key(Keys.Enter);
            var clips = Path.Combine(ExportFolder, "VoXnip");
            await Until(() => Directory.Exists(clips) &&
                Directory.EnumerateFiles(clips,"brief.md",SearchOption.AllDirectories).Any(), "实况未生成", 15000);
            var folder = Directory.GetDirectories(clips).MaxBy(Directory.GetLastWriteTimeUtc)!;
            var photo = File.ReadAllBytes(Path.Combine(folder,"Motion.jpg"));
            var clip = File.ReadAllBytes(Path.Combine(folder,"clip.mp4"));
            Require(photo.AsSpan().EndsWith(clip) && !File.Exists(Path.Combine(folder,"voice.wav")),
                "默认实况文件不应包含原声，且内嵌视频应与单独视频一致");
            await Task.Delay(290);
            Preview("motion-03-saved");
            Console.WriteLine("PASS 画布回放、Esc 保留选区和静音实况导出 · " + folder);
            await Key(Keys.Escape);
            await Until(() => !lab.IsOverlay(overlay), "语音圈注退出失败");
            Require(lab.clipboard.Unchanged, "语音标注取消时改写了剪贴板");
            Console.WriteLine("PASS 长按标号与圈注均收到真实离线转写，文字撤销、重做和接着输入通过");
        }

    }
}
