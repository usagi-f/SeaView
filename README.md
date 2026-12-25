# SeaView

A lightweight, fast image viewer for Windows 10 (64-bit) and later. Its user interface is modeled
on [NeeView](https://neelabo.github.io/NeeView/en-us/), with a smaller set of features. The app is
available in English and Japanese.

SeaView is at an early stage: it shows the images of a folder, one page at a time.

## Features

- Formats: bmp, jpg, gif, tiff, png, ico
- Open a file or a folder from the menu, by drag and drop, or from the command line
- EXIF orientation

Animated GIFs and multi-page TIFFs show their first frame only.

## Controls

The defaults follow NeeView, which reads from right to left.

| Action | Input |
| --- | --- |
| Next page | Left, left click, wheel down |
| Previous page | Right, right click, wheel up |
| First / last page | Ctrl+Right / Ctrl+Left |
| Go to a page | Drag the slider at the bottom |
| Open a file / folder | Ctrl+O / Ctrl+Shift+O |

## Roadmap

1. Basic viewer and speed check
2. Archives (including nested ones), two-page spread, fullscreen, prefetching
3. Drag to move, rotate and zoom, loupe, touch, slideshow
4. SVG, PDF, video, packaging

## Building

Install [Rust](https://rustup.rs/) and the Visual Studio C++ build tools, then run:

```
cargo build --release
```

`cargo test` runs the tests. The tests for image decoding run on Windows only.

## Measuring speed

`seaview.exe <folder> --bench report.txt` shows every page once and writes startup time, page turn
times and memory use to `report.txt`.

`scripts/compare.ps1` measures any set of viewers in the same way, by watching the screen:

```
./scripts/compare.ps1 -Viewers target/release/seaview.exe, C:\path\to\NeeView.exe
```
