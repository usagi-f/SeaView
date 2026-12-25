# SeaView

A lightweight, fast image viewer for Windows 10 (64-bit) and later. Its user interface is modeled
on [NeeView](https://neelabo.github.io/NeeView/en-us/), with a smaller set of features. The app is
available in English and Japanese.

## Speed

Compared with NeeView 46.3 (the ZIP package) on 13 JPEG files of 24 megapixels each:

| | SeaView | NeeView 46.3 |
| --- | --- | --- |
| Launch until the image is visible | 0.13 s | 2.07 s |
| Page turn | 36 ms | 98 ms |
| Private memory after showing all pages | 20 MB | 367 MB |

The times are medians of 5 launches and 12 page turns, measured on December 25, 2026 in
[this run](https://github.com/usagi-f/SeaView/actions/runs/51818812572) on a GitHub-hosted Windows
Server 2025 machine without a GPU. Both viewers ran with their default settings and the same window
size. NeeView has many more features, and results on a PC with a GPU will differ. See
[Measuring speed](#measuring-speed) to repeat the comparison.

## Features

- Images: bmp, jpg, gif, tiff, png, ico
- Archives: zip, rar, 7z, lzh, cbz, cbr, cb7, including archives inside archives
- Two-page spreads, with wide pages on their own, from right to left or from left to right
- Fullscreen
- Decoding ahead, so that the next pages appear at once
- Opening files, folders and archives from the menu, by drag and drop, or from the command line
- EXIF orientation

Not supported yet: animated GIFs and multi-page TIFFs (only the first frame is shown), archives
with a password, and archives split into volumes.

## Controls

The defaults follow NeeView.

| Action | Input |
| --- | --- |
| Next page | Left, left click, wheel down |
| Previous page | Right, right click, wheel up |
| First / last page | Ctrl+Right / Ctrl+Left |
| Previous / next folder or archive | Up / Down |
| Go to a page | Drag the slider at the bottom |
| One page / two pages | Ctrl+1 / Ctrl+2 |
| Fullscreen | F11, Esc to leave |
| Open a file / folder | Ctrl+O / Ctrl+Shift+O |

Left and Right swap when the reading direction is set to left to right. In fullscreen, move the
mouse to the bottom of the screen to see the slider.

## Archives and 7z.dll

SeaView reads archives with 7z.dll from [7-Zip](https://www.7-zip.org/). It looks for the DLL next
to `seaview.exe` first, and then in an installed 7-Zip. The builds made by the CI workflow include
it, together with its license.

Solid archives and archives inside archives are unpacked to a temporary folder, which is deleted
when the book is closed.

## Roadmap

1. ~~Basic viewer and speed check~~
2. ~~Archives, two-page spreads, fullscreen, decoding ahead~~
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

## License

SeaView is available under the [MIT License](LICENSE). 7z.dll is a separate work under the GNU LGPL
and the unRAR license restriction.
