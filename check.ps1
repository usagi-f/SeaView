. ./ui-lib.ps1
$S=1
$p = Start-Process target/release/seaview.exe tests/fixtures/book.zip -PassThru; Start-Sleep 3; $p.Refresh(); $h=$p.MainWindowHandle
[void][U]::MoveWindow($h,0,0,780,600,$true); [void][U]::SetForegroundWindow($h); Start-Sleep 1; Shot 1-tree
function Row($n,$y) { $b=[Drawing.Bitmap]::new(24,1); [Drawing.Graphics]::FromImage($b).CopyFromScreen(0,$y,0,0,$b.Size); "TITLE $n y=$y " + ((8..22 | % { "$($_):$($b.GetPixel($_,0).G)" }) -join ' ') }
[void][U]::SetCursorPos(80,178); [U]::mouse_event(2,0,0,0,$Z); [U]::mouse_event(4,0,0,0,$Z); Start-Sleep 1; Row search 125; Row selected 178; Shot 2-child
[void][U]::SetCursorPos(80,153); [U]::mouse_event(2,0,0,0,$Z); [U]::mouse_event(4,0,0,0,$Z); Start-Sleep 1; Row selected-root 153; Shot 3-root
[void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000); "TITLE exit $($p.HasExited) $($p.ExitCode)"
