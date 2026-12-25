. ./ui-lib.ps1
Add-Type 'using System; using System.Runtime.InteropServices; public static class X { [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c); [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h); }'
$W=1024; $S=0.6
function Start-It($n) { $script:p = Start-Process target/release/seaview.exe tests/fixtures/book.zip -PassThru; Start-Sleep 3; $p.Refresh(); [void][U]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep 1; "TITLE $n zoomed=$([X]::IsZoomed($p.MainWindowHandle))"; Shot $n }
function End-It { [void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000); "TITLE exit $($p.HasExited) $($p.ExitCode) $(Select-String maximized "$env:APPDATA/SeaView/settings.ini" | % Line)" }
Start-It 1-window; [void][X]::ShowWindow($p.MainWindowHandle,3); Start-Sleep 1; End-It
Start-It 2-restarted-maximized; Key 0x7A; Shot 3-fullscreen; Key 0x1B; Start-Sleep 1; "TITLE back zoomed=$([X]::IsZoomed($p.MainWindowHandle))"; Shot 4-esc-maximized; Key 0x7A; End-It
Start-It 5-closed-in-fullscreen-from-max; [void][X]::ShowWindow($p.MainWindowHandle,6); Start-Sleep 1; End-It
Start-It 6-closed-minimized-from-max; [void][X]::ShowWindow($p.MainWindowHandle,9); Start-Sleep 1; Shot 7-restored; Key 0x7A; End-It
Start-It 8-closed-in-fullscreen-from-window; End-It
