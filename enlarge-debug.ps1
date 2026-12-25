. ./ui-lib.ps1
New-Item -ItemType Directory small | Out-Null
$i=0; foreach ($s in @(80,60),@(60,90),@(90,135),@(300,30),@(1600,1200)) { $i++
  $b=[Drawing.Bitmap]::new($s[0],$s[1]); $g=[Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::FromArgb(255,40*$i,120,200-30*$i)); $g.DrawString("$i",[Drawing.Font]::new('Arial',[Math]::Min($s[0],$s[1])/2.5),[Drawing.Brushes]::White,2,2); $b.Save("small/$i.png") }
$p = Start-Process target/release/seaview.exe small -PassThru; Start-Sleep 3
[void][U]::MoveWindow($p.MainWindowHandle,0,0,800,640,$true); [void][U]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep 1
Shot 01-80x60-enlarged
Key 0x32 0x11; Key 0x25; Shot 02-spread-60x90-90x135
Key 0x31 0x11; Key 0x25 0x11; Key 0x27; Shot 03-300x30
Key 0x52 0x11; Shot 04-300x30-rotated
Key 0x25; Shot 05-large
Key 0x27 0x11; Key 0x56 0x12; Key 0x45; Shot 06-off-original-size
$p.Refresh(); "TITLE alive $(-not $p.HasExited)"; [void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000); Get-Content "$env:APPDATA/SeaView/settings.ini" | % { "TITLE  $_" }
