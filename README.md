# SeaView

A lightweight, fast image viewer for Windows 10 (64-bit) and later. Its user interface is modeled
on [NeeView](https://neelabo.github.io/NeeView/en-us/), with a smaller set of features. The app is
available in English and Japanese.

![SeaView with the bookshelf on the left and a photo on the right](docs/screenshots/bookshelf.png)

## Download

Get the ZIP file from the [latest release](https://github.com/usagi-f/SeaView/releases/latest),
extract it, and run `seaview.exe`. There is nothing to install. The program is not signed, so
Windows may show a warning when it is started for the first time.

## Speed

Compared with NeeView 46.3 (the ZIP package) on 13 JPEG files of 24 megapixels each:

| | SeaView | NeeView 46.3 |
| --- | --- | --- |
| Launch until the image is visible | 0.16 s | 2.08 s |
| Page turn | 32 ms | 90 ms |
| Private memory after showing all pages | 16 MB | 366 MB |

The times are medians of 5 launches and 12 page turns, measured on December 25, 2026 in
[this run](https://github.com/usagi-f/SeaView/actions/runs/51829002765) on a GitHub-hosted Windows
Server 2025 machine without a GPU. Both viewers ran with their default settings and the same window
size. NeeView has many more features, and results on a PC with a GPU will differ. See
[Measuring speed](#measuring-speed) to repeat the comparison.

## Features

<table>
  <tr>
    <td align="center"><img src="docs/screenshots/image.png" width="200" alt="A photo that fills the window, with the bookshelf hidden"><br>Only the image</td>
    <td align="center"><img src="docs/screenshots/menu.png" width="260" alt="The open View menu in dark colors"><br>Dark menus</td>
    <td align="center"><img src="docs/screenshots/video.png" width="260" alt="A video that is playing next to a list of PDF, SVG and archive files"><br>Video playback</td>
  </tr>
</table>

- Images: bmp, jpg, gif, tiff, png, ico, svg
- Archives: zip, rar, 7z, lzh, cbz, cbr, cb7, including archives inside archives
- PDF files, also inside archives
- Videos: mp4, mov, wmv, avi, mkv, webm and others, as far as Windows has the codecs
- Two-page spreads, with wide pages on their own, from right to left or from left to right
- A bookshelf panel with a folder tree and the content of the selected folder: sorting by name or
  date, search, quick access, a home folder, back and forward, and check marks on books that have
  been opened
- Every image fits the window: large ones shrink, and small ones grow unless that is turned off in
  the View menu
- Moving, zooming and rotating pages, and a loupe
- Touch gestures
- Fullscreen and slideshow
- Dark colors in the whole window, including the title bar and the menus
- Starts maximized if it was maximized when it was closed
- Decoding ahead, so that the next pages appear at once
- Opening files, folders and archives from the menu, by drag and drop, or from the command line
- EXIF orientation

Not supported yet: animated GIFs and multi-page TIFFs (only the first frame is shown), archives
or PDFs with a password, and archives split into volumes.

## Controls

The defaults follow NeeView.

| Action | Input |
| --- | --- |
| Next page | Left, left click, wheel down |
| Previous page | Right, right click, wheel up |
| Forward / back by one page, to change which pages form a spread | Shift+Left / Shift+Right |
| First / last page | Ctrl+Right / Ctrl+Left |
| Previous / next folder or archive | Up / Down |
| Go to a page | Drag the slider at the bottom |
| One page / two pages | Ctrl+1 / Ctrl+2 |
| Move a page that is larger than the window | Left or middle drag |
| Zoom | Ctrl+wheel, right button+wheel, Ctrl+drag, Ctrl++ / Ctrl+- |
| Rotate | Shift+drag, Ctrl+L / Ctrl+R |
| Reset zoom and rotation | Ctrl+0 |
| Loupe | Hold the left button, wheel to change its zoom |
| Slideshow | F5, Esc to stop |
| Fullscreen | F11, Esc to leave |
| Show or hide the bookshelf | B, or the button at the bottom left |
| Open a file / folder | Ctrl+O / Ctrl+Shift+O |

Left and Right swap when the reading direction is set to left to right. In fullscreen, move the
mouse to the bottom of the screen to see the slider, or tap the middle of the screen.

For videos, some of the controls differ:

| Action | Input |
| --- | --- |
| Pause / go on | Left click, tap, Space |
| Back / forward by 5 seconds | Left / Right |
| Volume | Wheel |
| Go to a time | Drag the slider at the bottom |

On a touch screen, tap the left or right third or swipe to turn pages, pinch to zoom, turn two
fingers to rotate, and hold a finger for the loupe.

### Bookshelf

Click a folder in the tree to list it. In the list, click a folder, an archive or an image to open
it, and double-click a folder to go into it. Up and Down open the previous and next book in the
order of the list. Right-click a folder to add it to the quick access or to make it the home
folder. Drag the edges of the tree and of the panel to change their widths. Without a file to open,
SeaView starts with the folder that was listed last.

The bookshelf and the list of opened books are kept in `%APPDATA%\SeaView`.

## Archives and 7z.dll

SeaView reads archives with 7z.dll from [7-Zip](https://www.7-zip.org/). It looks for the DLL next
to `seaview.exe` first, and then in an installed 7-Zip. The builds made by the CI workflow include
it, together with its license.

Solid archives and archives inside archives are unpacked to a temporary folder, which is deleted
when the book is closed.

## Building

Install [Rust](https://rustup.rs/) and the Visual Studio C++ build tools, then run:

```
cargo build --release
```

To publish a release, set the version in `Cargo.toml` and push a tag such as `v1.0.0`, or create
the release with such a tag on GitHub. The CI workflow then builds a ZIP file and attaches it to the
release.

`cargo test` runs the tests. The tests for image decoding run on Windows only.

## Measuring speed

`seaview.exe <folder> --bench report.txt` shows every page once and writes startup time, page turn
times and memory use to `report.txt`.

`scripts/compare.ps1` measures any set of viewers in the same way, by watching the screen:

```
./scripts/compare.ps1 -Viewers target/release/seaview.exe, C:\path\to\NeeView.exe
```

## License

SeaView is available under the [MIT License](LICENSE). The licenses of the libraries that are built
into it are in `Third-Party-Licenses.txt`, which comes with the builds. 7z.dll is a separate work under the GNU LGPL
and the unRAR license restriction.
