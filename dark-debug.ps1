. ./ui-lib.ps1
Add-Type 'using System; using System.Runtime.InteropServices; public static class X { [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c); }'
$S=0.75
$d = "$env:TEMP/pages"; [void](mkdir $d -Force)
1..7 | % { $b=[Drawing.Bitmap]::new(400,600); $g=[Drawing.Graphics]::FromImage($b); $g.Clear([Drawing.Color]::FromArgb(255,(30*$_),120,(250-30*$_))); $g.DrawString("$_",[Drawing.Font]::new('Arial',200),[Drawing.Brushes]::White,60,120); $b.Save("$d/$_.png") }
$p = Start-Process target/release/seaview.exe $d -PassThru; Start-Sleep 3; $p.Refresh(); $h=$p.MainWindowHandle
[void][U]::MoveWindow($h,0,0,780,600,$true); [void][U]::SetForegroundWindow($h); Start-Sleep 1; Key 0x42
Key 0x32 0x11; Shot 1-pair
Key 0x25; Shot 2-next
Key 0x25 0x10; Shot 3-forward-one
Key 0x25; Shot 4-next
Key 0x27; Shot 5-prev
Key 0x27 0x10; Shot 6-back-one
Key 0x42; [void][X]::ShowWindow($h,3); Start-Sleep 1; Shot 7-max; [void][X]::ShowWindow($h,9); Start-Sleep 1; Shot 8-restored
[void]$p.CloseMainWindow(); [void]$p.WaitForExit(5000); "TITLE exit $($p.HasExited) $($p.ExitCode)"
Remove-Item -Recurse "$env:APPDATA/SeaView" -ErrorAction SilentlyContinue
$new="target/release/seaview.exe"; $old="base/target/release/seaview.exe"
"TITLE order old new new old"
./scripts/compare.ps1 -Viewers $old, $new, $new, $old -Pages 40 -Launches 7 | Out-String -Width 200
