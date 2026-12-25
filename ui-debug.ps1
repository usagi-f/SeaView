. ./ui-lib.ps1
New-Item -ItemType Directory comic | Out-Null
1..5 | % {
  $b = [Drawing.Bitmap]::new(3000, 4000); $g = [Drawing.Graphics]::FromImage($b)
  $g.Clear([Drawing.Color]::FromArgb(255, 60 + 25 * $_, 200 - 20 * $_, 140))
  $g.DrawString("$_", [Drawing.Font]::new('Arial', 900), [Drawing.Brushes]::White, 300, 300)
  $f=[Drawing.Font]::new('Arial', 40); 0..19 | % { $r=$_; 0..5 | % { $g.DrawString("r$r c$_ detail", $f, [Drawing.Brushes]::Black, $_*500, $r*200) } }
  $b.Save("comic/$_.png")
}
Remove-Item "$env:APPDATA/SeaView/settings.ini" -ErrorAction Ignore
New-Item -ItemType Directory "$env:APPDATA/SeaView" -Force | Out-Null; "slideshow_seconds=1`nlang=ja`nshow_shelf=false" | Set-Content "$env:APPDATA/SeaView/settings.ini"
$p = Start-Process target/release/seaview.exe comic -PassThru; Start-Sleep 3
[void][U]::MoveWindow($p.MainWindowHandle,0,0,800,640,$true); [void][U]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep 1
Shot 01-start
[void][U]::SetCursorPos(400,250); [U]::keybd_event(0x11,0,0,$Z); 1..5 | % { [U]::mouse_event(0x800,0,0,120,$Z); Start-Sleep -Milliseconds 60 }; [U]::keybd_event(0x11,0,2,$Z); Start-Sleep 1; Shot 02-ctrl-wheel-zoom
Drag 400 300 550 420; Shot 03-dragged
Key 0x30 0x11; Shot 04-reset
Drag 600 300 500 480 0x10; Shot 05-shift-drag-rotated
Key 0x30 0x11; Drag 400 400 400 250 0x11; Shot 06-ctrl-drag-zoomed
Key 0x30 0x11; Key 0x52 0x11; Shot 07-rotate-right-fitted
Key 0x30 0x11; [void][U]::SetCursorPos(380,300); [U]::mouse_event(2,0,0,0,$Z); Start-Sleep 1; Shot 08-loupe
[U]::mouse_event(0x800,0,0,120,$Z);[U]::mouse_event(0x800,0,0,120,$Z);[U]::mouse_event(0x800,0,0,120,$Z);[U]::mouse_event(0x800,0,0,120,$Z); Start-Sleep 1; Shot 09-loupe-6x
[U]::mouse_event(4,0,0,0,$Z); Start-Sleep 1; Shot 10-loupe-closed-still-page-1
[U]::mouse_event(2,0,0,0,$Z);[U]::mouse_event(4,0,0,0,$Z); Start-Sleep 1; "TITLE click $(Title)"
[U]::mouse_event(8,0,0,0,$Z);[U]::mouse_event(16,0,0,0,$Z); Start-Sleep 1; "TITLE rightclick $(Title)"
[U]::mouse_event(8,0,0,0,$Z);[U]::mouse_event(0x800,0,0,120,$Z);Start-Sleep -Milliseconds 100;[U]::mouse_event(16,0,0,0,$Z); Start-Sleep 1; "TITLE right-wheel-zoom-stays $(Title)"
Key 0x30 0x11
[U]::Tap(100,300); "TITLE tap-left $(Title)"
[U]::Tap(700,300); "TITLE tap-right $(Title)"
[U]::Swipe(300,300,500,310); "TITLE swipe-right $(Title)"
[U]::Swipe(500,300,300,310); "TITLE swipe-left $(Title)"
[U]::Pinch(400,300,60,180,0); Shot 11-pinched
[U]::Swipe(300,300,450,400); Shot 12-touch-panned-same-page
Key 0x30 0x11; [U]::Pinch(400,300,150,150,1.57); Shot 13-two-finger-rotated
Key 0x30 0x11; [U]::HoldDown(350,300); Shot 14-touch-loupe; [U]::HoldUp(350,300); "TITLE after-hold $(Title)"
Key 0x7A; [U]::Tap(500,300); Start-Sleep 1; Shot 15-fullscreen-tap-slider; Key 0x1B
Key 0x74; Start-Sleep -Milliseconds 1500; "TITLE slideshow $(Title)"; Start-Sleep 5; "TITLE slideshow-end $(Title)"
Key 0x56 0x12; Shot 16-view-menu; Key 0x1B; Key 0x1B
$p.Refresh(); "TITLE alive $(-not $p.HasExited) private MB $([int]($p.PrivateMemorySize64/1MB))"
$p.Kill()
