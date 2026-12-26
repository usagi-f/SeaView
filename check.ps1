. ./ui-lib.ps1
$S=1
$p = Start-Process target/release/seaview.exe tests/fixtures/book.zip -PassThru; Start-Sleep 3; $p.Refresh(); $h=$p.MainWindowHandle
[void][U]::MoveWindow($h,0,0,780,600,$true); [void][U]::SetForegroundWindow($h); Start-Sleep 1; Shot 1-tree
$b=[Drawing.Bitmap]::new(40,400); [Drawing.Graphics]::FromImage($b).CopyFromScreen(0,0,0,0,$b.Size)
function Edge($n,$y0,$y1) { foreach ($x in 9..39) { foreach ($y in $y0..$y1) { $c=$b.GetPixel($x,$y); if ([Math]::Max($c.R,[Math]::Max($c.G,$c.B)) -gt 70) { "TITLE edge $n x=$x"; return } } } }
Edge search 115 135; Edge quick 146 160; Edge pc 218 232
Drag 150 400 200 400; Shot 2-tree-wider
[void][U]::SetCursorPos(80,178); [U]::mouse_event(2,0,0,0,$Z); [U]::mouse_event(4,0,0,0,$Z); Start-Sleep 1; Shot 3-selected
[void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000); "TITLE exit $($p.HasExited) $($p.ExitCode)"
