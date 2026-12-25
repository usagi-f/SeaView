. ./ui-lib.ps1
New-Item -ItemType Directory small | Out-Null
$i=0; foreach ($q in @(80,60),@(60,90),@(90,135),@(300,30),@(1600,1200)) { $i++
  $b=[Drawing.Bitmap]::new($q[0],$q[1]); $g=[Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::FromArgb(255,40*$i,120,200-30*$i)); $g.DrawString("$i",[Drawing.Font]::new('Arial',[Math]::Min($q[0],$q[1])/2.5),[Drawing.Brushes]::White,2,2); $b.Save("small/$i.png") }
$p = Start-Process target/release/seaview.exe small -PassThru; Start-Sleep 3
[void][U]::MoveWindow($p.MainWindowHandle,0,0,800,640,$true); [void][U]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep 1
Shot 01-80x60-enlarged
Key 0x32 0x11; Key 0x25; Shot 02-spread-60x90-90x135
Key 0x31 0x11; Key 0x25 0x11; Key 0x27; Shot 03-300x30
Key 0x52 0x11; Shot 04-300x30-rotated
Key 0x25; Shot 05-large
Key 0x27 0x11; Key 0x56 0x12; Key 0x45; Shot 06-off-original-size
Key 0x45 0x12; Key 0x1B; Key 0x1B
function Click($x,$y) { [void][U]::SetCursorPos($x,$y); Start-Sleep -Milliseconds 100; [U]::mouse_event(2,0,0,0,$Z); [U]::mouse_event(4,0,0,0,$Z); Start-Sleep -Milliseconds 900 }
Click 385 619; Shot 07-button-closed-shelf
[U]::Tap(25,619); Shot 08-button-touch-opened-shelf
Click 116 93; Shot 09-up
$p.Refresh(); "TITLE alive $(-not $p.HasExited)"; [void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000); "TITLE exit $($p.ExitCode)"
function Restart($name) { $script:p = Start-Process target/release/seaview.exe -PassThru; Start-Sleep 3; [void][U]::MoveWindow($p.MainWindowHandle,0,0,800,640,$true); [void][U]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep 1; Shot $name; [void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000) }
Restart 10-restarted-same-folder
$f="$env:APPDATA/SeaView/bookshelf.ini"; (Get-Content $f) -replace '^last=.*','last=C:\Gone' | Set-Content $f
Restart 11-folder-gone-home
Get-Content "$env:APPDATA/SeaView/settings.ini", $f | % { "TITLE  $_" }
