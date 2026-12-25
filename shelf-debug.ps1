. ./ui-lib.ps1
$W=1000; $S=0.85
function Click($x,$y,$n=1,$right) { [void][U]::SetCursorPos($x,$y); Start-Sleep -Milliseconds 100; $d,$u = if($right){8,16}else{2,4}; 1..$n | % { [U]::mouse_event($d,0,0,0,$Z); [U]::mouse_event($u,0,0,0,$Z) }; Start-Sleep -Milliseconds 900 }
function Send-Text($t) { [Windows.Forms.SendKeys]::SendWait($t); Start-Sleep -Milliseconds 500 }
$root='C:\Shelf'
'Alpha 2','Alpha 10','Empty','Parent\Child 1','Parent\Child 2' | % { New-Item -ItemType Directory "$root\$_" -Force | Out-Null }
function Img($path,$n,$hue) { $b=[Drawing.Bitmap]::new(600,800); $g=[Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::FromArgb(255,$hue,40*$n,150)); $g.DrawString("$n",[Drawing.Font]::new('Arial',300),[Drawing.Brushes]::White,50,150); $b.Save($path) }
1..3 | % { Img "$root\Alpha 2\$_.png" $_ 200; Img "$root\Alpha 10\$_.png" $_ 20; Img "$root\Parent\Child 1\$_.png" $_ 120; Img "$root\$_.png" $_ 90 }
1..30 | % { Compress-Archive "$root\Alpha 2\*.png" "$root\巻 $_.zip"; (Get-Item "$root\巻 $_.zip").LastWriteTime = (Get-Date).AddDays(-(($_*7)%31)) }
Remove-Item "$env:APPDATA/SeaView" -Recurse -ErrorAction Ignore
New-Item -ItemType Directory "$env:APPDATA/SeaView" -Force | Out-Null; "lang=ja" | Set-Content "$env:APPDATA/SeaView/settings.ini"
$p = Start-Process target/release/seaview.exe "`"$root\巻 3.zip`"" -PassThru; Start-Sleep 3
[void][U]::MoveWindow($p.MainWindowHandle,0,0,1000,640,$true); [void][U]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep 1
Shot 01-start-archive-marked
Key 0x28; "TITLE down=巻4 $(Title)"
Key 0x26; Key 0x26; Shot 02-up-up=巻2
# header is at client y 0..90, client starts near y 51; rows are 24 high; list starts at x 153
$row0=51+90+12
[U]::mouse_event(0,0,0,0,$Z); [void][U]::SetCursorPos(250,300); 1..15 | % { [U]::mouse_event(0x800,0,0,120,$Z) }; Start-Sleep 1
Click 250 $row0; Shot 03-clicked-first-row-Alpha2
Click 250 ($row0+24*4); "TITLE click row4 (image 1 or so) $(Title)"
Key 0x25; Shot 04-image-page-next
Click 250 ($row0+24*3) 2; Shot 05-doubleclick-Parent-entered
Click 22 93; Shot 06-home
Click 52 93; Shot 07-back
Click 116 93; Shot 08-up
Click 52 93; Click 52 93; Shot 09-back-twice-root
Click 195 93; Shot 10-sort-menu; Send-Text '{DOWN}{DOWN}{DOWN}{DOWN}{ENTER}'; Shot 11-sorted-date-desc
Click 200 122; Send-Text '1'; Shot 12-search-1
Send-Text '{ENTER}'; Send-Text '{DOWN}'; Send-Text '{ENTER}'; Shot 13-search-enter-opened-by-keyboard
Click 60 ($row0+24*3); Shot 14-tree-click
Click 60 ($row0+24*1) 1 $true; Shot 15-tree-context; Send-Text '{ESC}'
Click 60 ($row0+24*4) 2; Shot 16-tree-doubleclick-expand
Drag 148 400 220 400; Shot 17-tree-splitter
Drag 365 400 480 400; Shot 18-panel-splitter
Key 0x42; Shot 19-B-hidden; Key 0x42
Key 0x7A; Shot 20-fullscreen; Key 0x1B; Shot 21-back-from-fullscreen
Get-ChildItem "$env:APPDATA/SeaView" | % { "TITLE FILE $($_.Name)"; Get-Content $_ | % { "TITLE    $_" } }
$p.Refresh(); "TITLE alive $(-not $p.HasExited) private MB $([int]($p.PrivateMemorySize64/1MB))"
[void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000); "TITLE exited $($p.HasExited) code $($p.ExitCode)"
