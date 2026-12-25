. ./ui-lib.ps1
$W=1000; $S=0.85
function Click($x,$y,$n=1) { [void][U]::SetCursorPos($x,$y); Start-Sleep -Milliseconds 100; 1..$n | % { [U]::mouse_event(2,0,0,0,$Z); [U]::mouse_event(4,0,0,0,$Z) }; Start-Sleep -Milliseconds 900 }
"TITLE MF $((Get-WindowsFeature Server-Media-Foundation).InstallState) mfplat $(Test-Path C:/Windows/System32/mfplat.dll)"
$root='C:\Media'; New-Item -ItemType Directory $root | Out-Null
Copy-Item debug/*.* $root; Copy-Item tests/fixtures/basic.svg, tests/fixtures/book.pdf, tests/fixtures/mixed.zip $root
New-Item -ItemType Directory "$env:APPDATA/SeaView" -Force | Out-Null; "lang=ja`ntwo_pages=false" | Set-Content "$env:APPDATA/SeaView/settings.ini"
$p = Start-Process target/release/seaview.exe "`"$root\book.pdf`"" -PassThru; Start-Sleep 3
[void][U]::MoveWindow($p.MainWindowHandle,0,0,1000,640,$true); [void][U]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep 1
Shot 01-pdf-page1
Key 0x25; Shot 02-pdf-page2
[void][U]::SetCursorPos(600,300); [U]::keybd_event(0x11,0,0,$Z); 1..8 | % { [U]::mouse_event(0x800,0,0,120,$Z); Start-Sleep -Milliseconds 60 }; [U]::keybd_event(0x11,0,2,$Z); Start-Sleep 1; Shot 03-pdf-zoomed-sharp
$y=51+90+12
Click 250 $y; Shot 04-svg
[U]::keybd_event(0x11,0,0,$Z); [void][U]::SetCursorPos(650,330); 1..8 | % { [U]::mouse_event(0x800,0,0,120,$Z); Start-Sleep -Milliseconds 60 }; [U]::keybd_event(0x11,0,2,$Z); Start-Sleep 1; Shot 05-svg-zoomed
$p.Refresh(); "TITLE before video MB $([int]($p.PrivateMemorySize64/1MB))"
# order: basic.svg, book.pdf, clip2.wmv, damaged.mp4, mixed.zip, video
Click 250 ($y+24*5); Start-Sleep 2; Shot 06-mp4-playing
Click 650 300; Shot 07-paused; Start-Sleep 2; Shot 08-still-paused
Key 0x27; Key 0x27; Shot 09-skipped-10s
Click 540 612; Shot 10-slider-clicked
[void][U]::SetCursorPos(650,300); 1..3 | % { [U]::mouse_event(0x800,0,0,-120,$Z) }; Start-Sleep -Milliseconds 300; Shot 11-volume
Key 0x20; Start-Sleep 1; Key 0x7A; Shot 12-fullscreen
[void][U]::SetCursorPos(500,760); Start-Sleep 1; $W=1024; $H=768
$b=[Drawing.Bitmap]::new(1024,768); [Drawing.Graphics]::FromImage($b).CopyFromScreen(0,0,0,0,$b.Size); $m=[IO.MemoryStream]::new(); $b.Save($m,[Drawing.Imaging.ImageFormat]::Jpeg); "IMG 13-fullscreen-slider $([Convert]::ToBase64String($m.ToArray()))"; $W=1000
Key 0x1B; Shot 14-back
Click 250 ($y+24*2); Start-Sleep 4; Shot 15-wmv-ended
Click 250 ($y+24*3); Start-Sleep 1; Shot 16-damaged
Key 0x28; Start-Sleep 1; Shot 17-down-mixed-zip
Key 0x28; Start-Sleep 2; Shot 18-down-video; Key 0x26; "TITLE up $(Title)"
$p.Refresh(); "TITLE alive $(-not $p.HasExited) private MB $([int]($p.PrivateMemorySize64/1MB))"
[void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000); "TITLE exited $($p.HasExited) code $($p.ExitCode)"
