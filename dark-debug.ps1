. ./ui-lib.ps1
Add-Type 'using System; using System.Runtime.InteropServices; public static class X { [StructLayout(LayoutKind.Sequential)] public struct R { public int l,t,r,b; }  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c); [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h); [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r); }'
$S=1
function Rect { $r=[X+R]::new(); [void][X]::GetWindowRect($p.MainWindowHandle,[ref]$r); "$($r.l),$($r.t),$($r.r),$($r.b) zoomed=$([X]::IsZoomed($p.MainWindowHandle))" }
function At($x,$y,$click=1) { [void][U]::SetCursorPos($x,$y); Start-Sleep -Milliseconds 300; 1..$click | % { if ($_ -le $click) { [U]::mouse_event(2,0,0,0,$Z); [U]::mouse_event(4,0,0,0,$Z) } }; Start-Sleep -Milliseconds 800 }
$p = Start-Process target/release/seaview.exe tests/fixtures/book.zip -PassThru; Start-Sleep 3; $p.Refresh(); $h=$p.MainWindowHandle
[void][U]::MoveWindow($h,0,0,780,600,$true); [void][U]::SetForegroundWindow($h); Start-Sleep 1
"TITLE rect $(Rect)"; Shot 1-window
[void][U]::SetCursorPos(75,42); Start-Sleep 1; Shot 2-hover
At 75 42; Shot 3-view-menu; Key 0x1B; Key 0x1B
[void][U]::SetCursorPos(500,300); Key 0x12; Shot 4-alt; Key 0x1B
$q = Start-Process notepad -PassThru; Start-Sleep 3; [void][U]::SetForegroundWindow($q.MainWindowHandle); $q.Refresh(); [void][U]::MoveWindow($q.MainWindowHandle,500,350,300,250,$true); Start-Sleep 1; Shot 5-inactive
Stop-Process -Id $q.Id -ErrorAction SilentlyContinue; [void][U]::SetForegroundWindow($h); Start-Sleep 1
At 400 15 2; "TITLE dblclick $(Rect)"; Shot 6-maximized
At 400 10 2; "TITLE dblclick again $(Rect)"
Key 0x7A; Shot 7-fullscreen; Key 0x7A; Shot 8-back; "TITLE back $(Rect)"
Key 0x25 0x5B; Start-Sleep 1; "TITLE win+left $(Rect)"; Key 0x1B; Shot 9-snapped
[void][X]::ShowWindow($h,9); [void][U]::SetForegroundWindow($h); [void][U]::MoveWindow($h,0,0,780,600,$true); Start-Sleep 1
Drag 400 15 440 55; "TITLE dragged $(Rect)"; Drag 819 400 700 400; "TITLE resized $(Rect)"; Shot a-moved
[void][U]::MoveWindow($h,0,0,780,600,$true); Key 0x32 0x11; Start-Sleep 1; "TITLE two $(Title)"
Key 0x25 0x10; "TITLE shift+left $(Title)"; Shot b-shifted; Key 0x25; "TITLE left $(Title)"; Key 0x27; "TITLE right $(Title)"
Key 0x27 0x10; "TITLE shift+right $(Title)"; Key 0x27 0x10; "TITLE shift+right at start $(Title)"; At 118 42; Shot c-jump-menu; Key 0x52; "TITLE menu forward $(Title)"
At 118 42; Key 0x4B; "TITLE menu back $(Title)"
[void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000); "TITLE exit $($p.HasExited) $($p.ExitCode)"
Remove-Item -Recurse "$env:APPDATA/SeaView" -ErrorAction SilentlyContinue
./scripts/compare.ps1 -Viewers target/release/seaview.exe, base/target/release/seaview.exe -Launches 10 | Out-String -Width 200
