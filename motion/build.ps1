# Windows, Microsoft Huihui, FFmpeg and Playwright Chromium.
# Run from this repository with pwsh -File motion/build.ps1.
param([switch] $ReuseFrames)
$ErrorActionPreference='Stop'
$PSNativeCommandUseErrorActionPreference=$true
Set-Location (Split-Path $PSScriptRoot -Parent)
$work = (New-Item -ItemType Directory -Force -Path '.local/motion').FullName
if (!$ReuseFrames) {node motion/render.cjs $work}
$timeline=@(
    [ordered]@{start_ms=120;end_ms=1420;text='改成七点出发。';box=@(290,836,239,120)}
    [ordered]@{start_ms=1570;end_ms=2810;text='按钮换成蓝色。';box=@(68,1218,944,144)}
)
$timeline | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath "$work/timeline.json" -Encoding utf8
Add-Type -AssemblyName System.Speech
$synth=[System.Speech.Synthesis.SpeechSynthesizer]::new()
try {
    $synth.SelectVoice('Microsoft Huihui Desktop')
    $synth.Rate=1
    for($i=0;$i -lt $timeline.Count;$i++){
        $synth.SetOutputToWaveFile("$work/say$($i+1).wav")
        $synth.Speak($timeline[$i].text)
        $synth.SetOutputToNull()
    }
} finally {$synth.Dispose()}
ffmpeg -loglevel error -y -i "$work/cover.png" -frames:v 1 -q:v 1 -pix_fmt yuvj420p "$work/still.jpg"
$mix='[1:a]aresample=48000[a];[2:a]aresample=48000,adelay=1450:all=1[b];[a][b]amix=inputs=2:normalize=0,volume=2dB,apad,atrim=duration=3[voice]'
ffmpeg -loglevel error -y -framerate 30 -i "$work/shot%03d.png" -i "$work/say1.wav" -i "$work/say2.wav" -filter_complex $mix -map 0:v:0 -map '[voice]' -t 3 -vf 'scale=out_color_matrix=bt709,format=yuv420p' -colorspace bt709 -color_trc bt709 -color_primaries bt709 -c:v libx264 -profile:v high -level:v 4.0 -crf 16 -g 30 -bf 0 -movflags +faststart -c:a aac -ar 48000 -ac 1 -b:a 128k -map_metadata -1 "$work/clip.mp4"
node motion/pack.cjs $work VoXnip_01_MP.jpg
