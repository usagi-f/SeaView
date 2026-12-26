param($Exe, $Label)
. ./ui-lib.ps1
$W=1600; $S=0.5
$Z=[UIntPtr]::Zero
Set-DisplayResolution -Width 1920 -Height 1080 -Force -ErrorAction SilentlyContinue | Out-Null
"TITLE screen $([System.Windows.Forms.Screen]::PrimaryScreen.Bounds)"
$root="C:\perf"
if (!(Test-Path $root)) {
  [void](mkdir "$root\images","$root\books")
  $r=[Random]::new(1)
  1..12 | % { $b=[Drawing.Bitmap]::new(2400,3600); $g=[Drawing.Graphics]::FromImage($b); 1..400 | % { $g.FillEllipse([Drawing.SolidBrush]::new([Drawing.Color]::FromArgb($r.Next(256),$r.Next(256),$r.Next(256))),$r.Next(2400),$r.Next(3600),$r.Next(500),$r.Next(500)) }; $b.Save("$root\images\p$_.jpg",[Drawing.Imaging.ImageFormat]::Jpeg) }
  13..800 | % { Copy-Item "$root\images\p$(($_ % 12)+1).jpg" "$root\images\p$_.jpg" }
  1..400 | % { [void](mkdir "$root\books\folder $_"); Copy-Item tests/fixtures/book.zip "$root\books\book $_.zip" }
}
Remove-Item -Recurse "$env:APPDATA/SeaView" -ErrorAction SilentlyContinue
$phases="$env:TEMP\$Label.phases"; Remove-Item $phases -ErrorAction SilentlyContinue
$env:SEAVIEW_TRACE="$env:TEMP\$Label.trace"
function Phase($n) { "$([Environment]::TickCount64) $n" >> $phases }
function MoveTo($x,$y) { [void][U]::SetCursorPos($x,$y) }
function Down { [U]::mouse_event(2,0,0,0,$Z) }
function Up { [U]::mouse_event(4,0,0,0,$Z) }
function Sweep($from,$y,$amp) { MoveTo $from $y; Start-Sleep -Milliseconds 200; Down; $w=[Diagnostics.Stopwatch]::StartNew(); while ($w.ElapsedMilliseconds -lt 3000) { MoveTo (([int]($from+$amp*[Math]::Sin($w.ElapsedMilliseconds/250)))) $y; [Threading.Thread]::Sleep(1) }; MoveTo $from $y; Start-Sleep -Milliseconds 100; Up; Start-Sleep 1 }
$p = Start-Process $Exe "$root\images\p5.jpg" -PassThru; Start-Sleep 4; $p.Refresh(); $h=$p.MainWindowHandle
[void][U]::MoveWindow($h,0,0,1600,1000,$true); [void][U]::SetForegroundWindow($h); Start-Sleep 2
MoveTo 260 178; Down; Up; Start-Sleep -Milliseconds 100; Down; Up; Start-Sleep 2; Shot "$Label-1"
Phase panel-splitter; Sweep ([int]$env:PX) 600 120
Phase -; Shot "$Label-2"
Phase tree-splitter; Sweep ([int]$env:TX) 600 60
Phase -; Shot "$Label-3"
MoveTo 260 500; Start-Sleep -Milliseconds 300
Phase list-wheel; 1..60 | % { [U]::mouse_event(0x800,0,0,$(if ($_ -le 40) {-120} else {120}),$Z); Start-Sleep -Milliseconds 30 }; Start-Sleep 1
Phase -; Shot "$Label-4"
Phase click-images; foreach ($y in 300,325,350,375,400,425,450,475) { MoveTo 260 $y; Down; Up; Start-Sleep -Milliseconds 700 }
Phase -; Shot "$Label-5"
[void]$p.CloseMainWindow(); [void]$p.WaitForExit(8000); "TITLE exit $($p.HasExited) $($p.ExitCode)"
"RES #### $Label images"; python analyze.py $env:SEAVIEW_TRACE $phases
Remove-Item $phases; $env:SEAVIEW_TRACE="$env:TEMP\$Label.trace2"
$p = Start-Process $Exe "$root\books\book 3.zip" -PassThru; Start-Sleep 4; $p.Refresh(); $h=$p.MainWindowHandle
[void][U]::MoveWindow($h,0,0,1600,1000,$true); [void][U]::SetForegroundWindow($h); Start-Sleep 2
MoveTo 260 500; Start-Sleep -Milliseconds 300; Shot "$Label-6"
Phase books-wheel; 1..60 | % { [U]::mouse_event(0x800,0,0,$(if ($_ -le 40) {-120} else {120}),$Z); Start-Sleep -Milliseconds 30 }; Start-Sleep 1
Phase click-books; foreach ($y in 300,325,350,375,400,425,450,475) { MoveTo 260 $y; Down; Up; Start-Sleep -Milliseconds 700 }
Phase -; Shot "$Label-7"
Phase list-keys; MoveTo 260 500; 1..60 | % { [U]::keybd_event(0x28,0,0,$Z); [U]::keybd_event(0x28,0,2,$Z); Start-Sleep -Milliseconds 40 }; Start-Sleep 1
Phase -; 
[void]$p.CloseMainWindow(); [void]$p.WaitForExit(8000); "TITLE exit $($p.HasExited) $($p.ExitCode)"
"RES #### $Label books"; python analyze.py $env:SEAVIEW_TRACE $phases
