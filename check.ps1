. ./ui-lib.ps1
$W=1000; $S=0.6
$p = Start-Process target/release/seaview.exe tests/fixtures/basic.png -PassThru; Start-Sleep 3; $p.Refresh(); $h=$p.MainWindowHandle
[void][U]::MoveWindow($h,0,0,1000,800,$true); [void][U]::SetForegroundWindow($h); Start-Sleep 1
Drag 700 400 800 500; Shot 1-fits-dragged
function Zoom($n,$d) { [void][U]::SetCursorPos(750,400); [U]::keybd_event(0x11,0,0,$Z); 1..$n | % { [U]::mouse_event(0x800,0,0,$d,$Z); Start-Sleep -Milliseconds 100 }; [U]::keybd_event(0x11,0,2,$Z); Start-Sleep 1 }
Zoom 1 120; Shot 2-zoomed; Drag 700 400 800 500; Shot 3-wide-dragged
Zoom 5 120; Shot 4-large; Drag 700 400 800 500; Shot 5-large-dragged
Zoom 9 -120; Shot 6-small; Drag 700 400 800 500; Shot 7-small-dragged
[void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000); "TITLE exit $($p.HasExited) $($p.ExitCode)"
