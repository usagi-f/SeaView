. ./ui-lib.ps1
$W=1024; $S=0.6
function Start-It($a) { $script:p = if ($a) { Start-Process target/release/seaview.exe $a -PassThru } else { Start-Process target/release/seaview.exe -PassThru }; Start-Sleep 3; $p.Refresh(); [void][U]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep 1 }
function End-It { [void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000); "TITLE exit $($p.HasExited) $($p.ExitCode) $(Select-String fullscreen "$env:APPDATA/SeaView/settings.ini")" }
Start-It 'tests/fixtures/book.zip'; Shot 1-window; Key 0x7A; Shot 2-fullscreen; End-It
Start-It 'tests/fixtures/book.zip'; Shot 3-restarted-fullscreen; Key 0x25; Shot 4-next-page; Key 0x1B; Shot 5-esc-window; End-It
Start-It; Shot 6-restarted-window; Key 0x7A; End-It
Start-It; Shot 7-fullscreen-without-file; Key 0x7A; Shot 8-f11-window; End-It
