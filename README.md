**English** · [简体中文](README.zh-CN.md) · [日本語](README.ja.md)

> VoXnip 0.1.2 is available for Windows. Try [table extraction, color palettes and stitching previews](plugins/README.md). [Glass performance checks](docs/glass-performance.md)

> Using portable 0.1.0 or 0.1.1? Choose **General & appearance → Check for updates**. When ready, quit from the system tray, wait a moment and reopen the same executable. Closing Settings leaves the app running. Update plugins separately.
>
> In this test build, the first-use prompt opens when you click Download model or Use model. Describe selection runs immediately. You can change languages per capture, translate mixed English and Japanese, or translate just the text selected in OCR.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="brand/VoXnip-dark.svg">
  <img src="brand/VoXnip.svg" width="300" alt="VoXnip">
</picture>

# Capture, annotate, and ask for changes

VoXnip is a lightweight screenshot framework designed to replace the Windows Snipping Tool.

As voice input becomes a natural part of everyday work, I’ve been experimenting with ways to bring transcription into the screenshot editor.

Ever kept WeChat open just to take screenshots because the Windows tool gets in your way? Even in WeChat, it’s easy to move a pen stroke by accident. Worse, the editor can close unexpectedly and take all your carefully placed notes with it.

That’s why I’m building VoXnip. I want a single tool that stays light in the background, looks good, and makes everyday captures easy. Plugins and small local models give me room to explore what else it could do.

**0.1.2 · Windows 11 x64 · Portable**  No sign-in. Runs as a standard user. The settings window requires Microsoft Edge WebView2.

| Download | What’s included |
| --- | --- |
| [Portable ZIP](https://github.com/LizzardKevin/VoXnip/releases/download/v0.1.2/VoXnip-0.1.2-windows-x64-portable.zip) · ~3.2 MB | Capture, annotate, copy, save, pin and replay. No plugins or models required. |
| [Portable ZIP with Agent](https://github.com/LizzardKevin/VoXnip/releases/download/v0.1.2/VoXnip-0.1.2-windows-x64-portable-with-Agent.zip) · ~51 MB | Everything in the base edition, plus experimental local text and image analysis. The signed Agent plugin is already enabled. Download the model files separately (about 3.41 GB) before your first AI task. |

Extract the entire ZIP into a new folder you can write to, then double-click `VoXnip.exe`. If you chose the Agent edition, keep the included `Data` folder. Install transcription and other optional plugins separately as you need them. [Release notes](docs/release-0.1.2.md) · [Changelog](CHANGELOG.md)

## 01 · Capture and annotate a screenshot

“Could we make the pelican’s red cap a little bigger?” When the pelican pedals into position, press **Alt+A** to freeze the frame. Select the illustration and draw an arrow pointing to the cap. To quickly capture a whole window or an individual control, hold **Alt** while selecting and let VoXnip snap to it.

![Alt+A freezes the cycling pelican. An arrow points to the red cap, and one screenshot joins the existing chat draft](docs/media/capture.gif)
<details>
<summary>See the arrow pointing to the red cap</summary>

![See the arrow pointing to the red cap](docs/media/capture.png)

</details>

## 02 · Type or dictate your notes

Draw a circle or place a numbered marker. Depending on the mode you chose, VoXnip opens a text box or starts transcribing your voice. You can go straight from marking a spot to explaining it without switching tools. Each note stays the same color as its marker. Press Play to see the annotations in the order you added them.

For voice input, install SenseVoice under **Plugins → Add component** or import the speech component offline. Right-click the pen or number tool, or click the small triangle beside it, to switch between text and voice. You can type directly into the text box without installing transcription.

![A circle and number link the spoken comments to the ride title and sign-up button, then the annotations replay](docs/media/voice.gif)
<details>
<summary>See both markers and their matching comments</summary>

![See both markers and their matching comments](docs/media/voice.png)

</details>

## 03 · Give a coding assistant your screenshot, replay, and notes

Click in your coding assistant’s message box, then capture and annotate the image in VoXnip. Click **Live** to add the final PNG, an MP4 replay, and editable notes to the same draft. You can adjust this behavior in Settings.

Attachment support and automatic pasting vary by app. In my tests, VoXnip pasted annotated images directly into the message box in ChatGPT, OpenCode, and WeChat.

![The simulated ChatGTP coding assistant keeps the original draft, adds the pelican image and replay, and lets you add “Keep the cap.”](docs/media/draft.gif)
<details>
<summary>See the attachments and editable text</summary>

![See the attachments and editable text](docs/media/draft.png)

</details>

## 04 · Customize your tools

Do you usually draw freehand or circle a detail and explain it? To start with voice annotations, open **Annotation & tools**, click the arrow beside the pen, and choose **Circle & speak**. Drag the pen to the first slot and release the mouse button. Press Esc to cancel a drag. On your next capture, press P to start circling.

Some tools offer plain, text, and voice modes. Arrows can be straight or have multiple segments. Your defaults also apply when you use a shortcut or reopen a pinned image for editing. A temporary switch during a capture affects only that edit.

![Select Circle & speak, move it to the first slot, then capture the cycling pelican with the new default](docs/media/tools.gif)
<details>
<summary>See the pen mode menu</summary>

![See the pen mode menu](docs/media/tools.png)

</details>

## 05 · Small local model · Experimental

**I’m still exploring how a small local model can help with screenshots. It can make mistakes when shortening text or analyzing a selection. Please check the result.**

The Agent edition gives you access to **Agent settings** on first launch. Choose **Review terms** and accept the Microsoft runtime terms before using the local model. Click **Download model** to get the Qwen3.5-4B text model and vision adapter. Once the files are verified, the bundled llama.cpp engine runs them on your computer. It uses the GPU by default. If you run into compatibility issues, turn on **Use CPU only**. The first load can take a while.

It’s easy to say more than you meant to when dictating. Those extra details can give an agent useful context and make for a better prompt. A teammate reading a screenshot may just want the gist.

**Compact replaces all the text in the box**, even if you’ve selected only a few words. With animations on, the new text is briefly highlighted. Press Ctrl+Z to undo the change or Esc to cancel while it’s running.

Text-only tasks don’t read your screenshot. The local model sees an image only when you choose **Describe selection** and confirm. It receives just the selected area, with annotations and redactions already applied. I’m still testing how useful this is in practice.

![Compact shortens the whole note about the pelican stopping for ducklings, then one undo restores it](docs/media/compact.gif)
<details>
<summary>See the shortened ride notes</summary>

![See the shortened ride notes](docs/media/compact.png)

</details>

## 06 · Extend VoXnip with plugins

Scrolling capture, enhanced pins, replay and Motion Photo export are built in. Hold the middle mouse button to pick tools and colors. History keeps the last 50 results by default. Editable history also stores pixels under masks.

Open **Plugins → Official plugins** for Agent, recognition (handwriting, text and QR codes), selection translation, sensitive data masking, image stitching, table extraction and color palettes. Speech recognition is a separate component. [Plugin format and publisher verification](plugins/README.md)

![Select PELICAN 2048 on the rider card. The action changes to Copy text](docs/media/ocr.gif)
<details>
<summary>See the highlighted rider number</summary>

![See the highlighted rider number](docs/media/ocr.png)

</details>

Updating the app preserves your plugin preferences. Select an installed plugin in the catalog to check its version.

## Everyday controls

| Task | How |
| --- | --- |
| Start and select | Alt+A, plus up to two custom shortcuts. Toggle Print Screen and Win+Shift+S separately. Hold Alt to snap, Shift to constrain proportions. Arrow keys move 1 pixel, Ctrl+arrow moves 10. |
| Add text | Click once to type freely and choose your own font size. Drag out a box to have the text wrap and resize to fit. Enter starts a new line. Esc or Ctrl+Enter finishes editing. |
| Revise | Ctrl+Z undoes. Ctrl+Y or Ctrl+Shift+Z redoes. Hold Space to hide the toolbar. |
| Sample and pin | Press C before selection to copy a color. Pin the image, scroll to zoom and press E to edit again. |
| Finish | Ctrl+C copies the image or the selected recognition result. Ctrl+S saves. Esc exits the current tool or editor before cancelling the capture. |

## Before you start

- **Drafts and privacy** · In WeChat, VoXnip only tries to paste images. In some WeChat 4.2 windows, it checks the appearance of the input area and the caret locally without reading the conversation. Switching fields, using a password box or terminal, or running the two apps at different privilege levels can prevent pasting. If you copy something else in the meantime, VoXnip preserves the newer clipboard item. Cover sensitive details with a solid, opaque fill and check the result before sharing.
- **Replay and audio** · VoXnip rebuilds the replay from the annotations you keep. Redactions apply from the first frame. Replay requires Windows media components. Right-click Play to save a Motion Photo. Some viewers show only the JPEG cover. Original audio is off by default. If you enable **Include voice in replay**, editing the transcript won’t change the recording. [Read a Motion Photo](agents/read-motion-photo/SKILL.md)
- **Moving and updating** · When upgrading, quit VoXnip and make a backup first. Keep your existing `Data` folder and avoid overwriting its settings, models, and plugins. Screenshots default to `Data/Captures`. Launch at sign-in and automatic updates are off by default. Quitting releases the shortcuts. The updater checks only stable releases with matching signed files and skips prereleases. Signatures let you verify the source and integrity of a plugin. Only run plugins you trust.
- **Themes and licenses** · We made small adjustments to all six theme icons. Product names identify color inspiration only and imply no affiliation or endorsement. See `THIRD-PARTY-NOTICES.txt` in the ZIP. Use or redistribution of the Microsoft runtime in Agent requires agreement to `AGENT-TERMS.txt`. The base ZIP omits these files.
- **Credits** · [MIT license](LICENSE) · [Build from source](docs/build.md) · [Roadmap](ROADMAP.md). Interaction references include [RustPin](https://github.com/just4pepsi/RustPin), [AirSnip](https://github.com/bd-dxg/airsnip) and [Snippy](https://github.com/copypastedusername/snippy). [Liquid Glass](prototype/vendor/liquid-glass/UPSTREAM), [Noto Sans SC](https://github.com/notofonts/noto-cjk) and other components retain their respective licenses.
