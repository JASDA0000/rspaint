# RSPaint

English | [ไทย](README.th.md)

A Paint-like image editor written in Rust, with layers, a grid and snapping. Free and open source (MIT).

![RSPaint window](assets/screenshot.png)

## What it does

- Layers: opacity, lock, hide, reorder, merge, flip, rotate
- Drop picture files in as layers, then move or resize them with snapping to the grid, edges and centers of other pictures
- Click a picture to select its layer: with the Select or Move tool, or with Cmd (Ctrl on Windows) held in any tool
- Drag the white squares around the image to make its background larger or smaller. Pasting a larger picture makes it grow by itself
- Select a part and delete it with sharp or soft edges, make it vanish into the background, or pixelate it. The last two can also take only the text (no AI, all on your computer)
- Brush, eraser, fill, color picker, lines, shapes and text
- Arrow keys move a picture and speed up while held
- English and Thai interface. It starts in your system's language and can be changed in the **View** menu
- Saves projects with their layers as `.ora` (OpenRaster) and exports PNG, JPG, WebP and BMP

All tools and shortcuts are listed in the **Help** menu.

## Install

Download from [Releases](https://github.com/JASDA0000/rspaint/releases).

**macOS:** open `RSPaint-macos.dmg` and drag RSPaint onto Applications. It runs on Apple Silicon and Intel Macs.

The app is not notarized by Apple yet, so macOS refuses to open it the first time. Try to open it once, then go to System Settings → Privacy & Security → **Open Anyway** ([Apple's guide](https://support.apple.com/en-us/102445)). Only do this if you downloaded it from this repository and checked the file.

**Windows:** run `RSPaint-windows-x64-setup.exe`. It needs no administrator rights, adds RSPaint to the Start menu and can be removed in Settings → Apps. The file is not signed yet, so SmartScreen may warn you.

**Linux:** build it yourself as shown below. The Thai interface needs a Thai font such as `fonts-thai-tlwg`.

## Updates

When it starts, RSPaint asks GitHub whether there is a newer version. With **Help → Update Automatically** ticked, as it is at first, the new version is downloaded, checked against `SHA256SUMS.txt` and put in place when you close the app. Without the tick you only get a button in the bottom right corner of the window and decide yourself. **Help → Check for Updates…** looks right away.

Version 0.2.0 and older cannot do this, so download the next version once by hand. Copies you built yourself on Windows or Linux are not replaced.

## Check that a download is genuine

GitHub Actions builds the files in Releases from the code in this repository. Check one with the [GitHub CLI](https://cli.github.com):

```bash
gh attestation verify RSPaint-macos.dmg --repo JASDA0000/rspaint
```

Or compare its SHA-256 with `SHA256SUMS.txt`.

## Privacy

RSPaint goes online only to look for and download new versions from GitHub, as described under Updates. It sends nothing about you or your pictures and collects no statistics; like any website, GitHub sees your IP address. It reads and writes only the files you choose, reads the installed fonts, uses the clipboard when you copy or paste, and remembers the language and update setting you picked in the app's data folder.

If your antivirus flags it, please open an issue with the antivirus name, the detection name and the RSPaint version.

## Build

You need a recent [Rust](https://rustup.rs).

```bash
cargo run --release
```

```bash
cargo test
```

To make `RSPaint.app` and `RSPaint-macos.dmg` on macOS:

```bash
./bundle-macos.sh
```

## License

[MIT](LICENSE). The libraries and fonts it includes are listed in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).
