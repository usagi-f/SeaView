. ./ui-lib.ps1
$W=1600; $S=0.5
$root="C:\chk"; [void](mkdir "$root\with images","$root\empty\sub")
Copy-Item tests/fixtures/basic.png "$root\with images\1.png"; Copy-Item tests/fixtures/basic.jpg "$root\with images\2.jpg"
Set-DisplayResolution -Width 1920 -Height 1080 -Force -ErrorAction SilentlyContinue | Out-Null
Remove-Item -Recurse "$env:APPDATA/SeaView" -ErrorAction SilentlyContinue
function Click($x,$y,$n=1) { [void][U]::SetCursorPos($x,$y); 1..$n | % { [U]::mouse_event(2,0,0,0,$Z); [U]::mouse_event(4,0,0,0,$Z) }; Start-Sleep 1 }
$p = Start-Process target/release/seaview.exe "`"$root\with images`"" -PassThru; Start-Sleep 3; $p.Refresh(); $h=$p.MainWindowHandle
[void][U]::MoveWindow($h,0,0,1000,800,$true); [void][U]::SetForegroundWindow($h); Start-Sleep 1; Shot 1-folder
Click 240 153; Shot 2-empty-clicked
Click 240 178; Shot 3-images-clicked
Click 240 153 2; Shot 4-entered-empty
Drag 992 400 1300 400; Shot 5-window-resized
Key 0x26; Shot 6-after
[U]::keybd_event(0x11,0,0,$Z); [void][U]::SetCursorPos(900,300); 1..4 | % { [U]::mouse_event(0x800,0,0,120,$Z); Start-Sleep -Milliseconds 100 }; [U]::keybd_event(0x11,0,2,$Z); Start-Sleep 1; Shot 7-zoomed
Drag 900 300 1000 400; Shot 8-dragged
[void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000); "TITLE exit $($p.HasExited) $($p.ExitCode)"; Get-Content "$env:APPDATA/SeaView/history.txt" | % { "TITLE history $_" }
$new="target/release/seaview.exe"; $old="base/target/release/seaview.exe"
"RES order old new new old"
./scripts/compare.ps1 -Viewers $old, $new, $new, $old -Pages 40 -Launches 7 | Out-String -Width 200 | % { $_ -split "`n" } | ? { $_ -match 'median|all pages|missed' } | % { "RES $_" }
