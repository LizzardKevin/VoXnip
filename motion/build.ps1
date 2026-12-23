# Windows, FFmpeg and Playwright Chromium.
# Run from this repository with pwsh -File motion/build.ps1.
# Review .local/motion/VoXnip_01_MP.jpg before updating the tracked sample.
param([switch] $ReuseFrames)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Set-Location (Split-Path $PSScriptRoot -Parent)
$work = (New-Item -ItemType Directory -Force -Path '.local/motion').FullName
if (!$ReuseFrames) {node motion/render.cjs $work}
$timeline=@(
    [ordered]@{start_ms=120;end_ms=1420;text='改成七点出发。';box=@(290,836,239,120);source='example-text';audio='synthetic-tone'}
    [ordered]@{start_ms=1570;end_ms=2810;text='按钮换成蓝色。';box=@(68,1218,944,144);source='example-text';audio='synthetic-tone'}
)
$timeline | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath "$work/timeline.json" -Encoding utf8
# 两声纯音只提示标注开始。文字为预写示例，音轨不使用任何录音或语音库。
$shape = 'r=48000:d=0.38,afade=t=in:d=0.012,afade=t=out:st=0.05:d=0.33:curve=qua'
$tones = "sine=f=660:${shape},adelay=$($timeline[0].start_ms)[a];" +
         "sine=f=880:${shape},adelay=$($timeline[1].start_ms)[b];" +
         '[a][b]amix=inputs=2:normalize=0,apad=whole_dur=3'
ffmpeg -loglevel error -y -i "$work/cover.png" -frames:v 1 -q:v 1 -pix_fmt yuvj420p "$work/still.jpg"
ffmpeg -loglevel error -y -framerate 30 -i "$work/shot%03d.png" -f lavfi -i $tones -map 0:v:0 -map 1:a:0 -t 3 -vf 'scale=out_color_matrix=bt709,format=yuv420p' -colorspace bt709 -color_trc bt709 -color_primaries bt709 -c:v libx264 -profile:v high -level:v 4.0 -crf 16 -g 30 -bf 0 -movflags +faststart -c:a aac -ar 48000 -ac 1 -b:a 128k -map_metadata -1 "$work/clip.mp4"
node motion/pack.cjs $work "$work/VoXnip_01_MP.jpg"
