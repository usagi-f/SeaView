<#
.SYNOPSIS
Compares image viewers by watching the screen, so every viewer is measured the same way.

.DESCRIPTION
Each test image has a large solid color patch in its center. The script starts a viewer, or
presses the Left key (next page), and waits until the color of a point near the center of the
window changes to the expected one. The point lies a bit to the right, because a side panel
shifts the image. Do not touch the mouse or keyboard while it runs.

.EXAMPLE
./scripts/compare.ps1 -Viewers target/release/seaview.exe, C:\Tools\NeeView\NeeView.exe
#>
param(
    [Parameter(Mandatory)] [string[]] $Viewers,
    [int] $Launches = 5,
    [int] $Pages = 13,
    [string] $ScreenshotDir
)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Drawing, UIAutomationClient, UIAutomationTypes

Add-Type -TypeDefinition @'
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Threading;

public static class Probe {
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int L, T, R, B; }
    delegate bool EnumProc(IntPtr hwnd, IntPtr param);
    [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc f, IntPtr param);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr hwnd);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out RECT r);
    [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr hwnd);
    [DllImport("gdi32.dll")] static extern uint GetPixel(IntPtr dc, int x, int y);
    [DllImport("user32.dll")] static extern bool MoveWindow(IntPtr hwnd, int x, int y, int w, int h, bool repaint);
    [DllImport("user32.dll")] static extern bool SetForegroundWindow(IntPtr hwnd);
    [DllImport("user32.dll")] static extern void keybd_event(byte vk, byte scan, uint flags, UIntPtr extra);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    static readonly IntPtr Screen = GetDC(IntPtr.Zero);

    public static void DpiAware() { SetProcessDpiAwarenessContext((IntPtr)(-4)); }

    // The largest visible window of the process.
    static IntPtr Window(int pid, out RECT best) {
        IntPtr found = IntPtr.Zero; RECT rect = new RECT(); long area = 0;
        EnumWindows((h, p) => {
            uint owner; RECT r;
            GetWindowThreadProcessId(h, out owner);
            if (owner == pid && IsWindowVisible(h) && GetWindowRect(h, out r)) {
                long a = (long)(r.R - r.L) * (r.B - r.T);
                if (a > area) { area = a; found = h; rect = r; }
            }
            return true;
        }, IntPtr.Zero);
        best = rect;
        return found;
    }

    // Milliseconds until the point has the color (0xBBGGRR), or -1.
    public static double WaitColor(int pid, uint color, Stopwatch watch, int timeoutMs) {
        while (watch.ElapsedMilliseconds < timeoutMs) {
            RECT r;
            if (Window(pid, out r) != IntPtr.Zero) {
                uint c = GetPixel(Screen, r.L + (r.R - r.L) * 65 / 100, (r.T + r.B) / 2);
                bool near = c != 0xFFFFFFFF;
                for (int s = 0; s < 24; s += 8)
                    near &= Math.Abs((int)(c >> s & 255) - (int)(color >> s & 255)) < 40;
                if (near) return watch.Elapsed.TotalMilliseconds;
            }
            Thread.Sleep(1);
        }
        return -1;
    }

    static void Key(byte vk, bool extended) {
        uint e = extended ? 1u : 0u;
        keybd_event(vk, 0, e, UIntPtr.Zero);
        keybd_event(vk, 0, e | 2u, UIntPtr.Zero);
    }

    // Gives every viewer the same window size, and the keyboard.
    public static void Arrange(int pid) {
        RECT r;
        IntPtr hwnd = Window(pid, out r);
        MoveWindow(hwnd, 20, 20, 980, 700, true);
        SetForegroundWindow(hwnd);
    }

    public static Stopwatch PressLeft() {
        Stopwatch watch = Stopwatch.StartNew();
        Key(0x25, true);
        return watch;
    }
}
'@
[Probe]::DpiAware()

$colors = @(
    @{ Brush = [Drawing.Brushes]::Red; Value = 0x0000FF },
    @{ Brush = [Drawing.Brushes]::Lime; Value = 0x00FF00 },
    @{ Brush = [Drawing.Brushes]::Blue; Value = 0xFF0000 }
)
$folder = Join-Path ([IO.Path]::GetTempPath()) "seaview-compare-$PID"
New-Item -ItemType Directory $folder | Out-Null

# 24-megapixel JPEGs with enough detail around the patch to make decoding realistic.
$random = [Random]::new(1)
for ($i = 0; $i -lt $Pages; $i++) {
    $bitmap = [Drawing.Bitmap]::new(6000, 4000)
    $g = [Drawing.Graphics]::FromImage($bitmap)
    for ($n = 0; $n -lt 3000; $n++) {
        $c = [Drawing.Color]::FromArgb($random.Next(256), $random.Next(256), $random.Next(256))
        $brush = [Drawing.SolidBrush]::new($c)
        $g.FillRectangle($brush, $random.Next(6000), $random.Next(4000), $random.Next(300), $random.Next(300))
        $brush.Dispose()
    }
    $g.FillRectangle($colors[$i % 3].Brush, 1500, 1000, 3000, 2000)
    $g.Dispose()
    $bitmap.Save((Join-Path $folder ('{0:d2}.jpg' -f $i)), [Drawing.Imaging.ImageFormat]::Jpeg)
    $bitmap.Dispose()
}
$first = Join-Path $folder '00.jpg'

function Start-Viewer($exe) {
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $process = Start-Process $exe -ArgumentList "`"$first`"" -PassThru
    $time = [Probe]::WaitColor($process.Id, $colors[0].Value, $watch, 20000)
    [pscustomobject]@{ Process = $process; Time = $time }
}

function Stop-Viewer($process) {
    [void]$process.CloseMainWindow()
    if (-not $process.WaitForExit(5000)) { $process.Kill(); $process.WaitForExit() }
}

# Accepts a first-run dialog, such as NeeView's initial settings, with its default choices.
function Confirm-FirstRun($process) {
    $ae = [Windows.Automation.AutomationElement]
    $ofProcess = [Windows.Automation.PropertyCondition]::new($ae::ProcessIdProperty, $process.Id)
    $isOk = [Windows.Automation.PropertyCondition]::new($ae::NameProperty, 'OK')
    $window = $ae::RootElement.FindFirst('Children', $ofProcess)
    $button = if ($window) { $window.FindFirst('Descendants', $isOk) }
    if (-not $button) { return }
    $button.GetCurrentPattern([Windows.Automation.InvokePattern]::Pattern).Invoke()
    Start-Sleep 5
}

function Save-Screenshot($name) {
    if (-not $ScreenshotDir) { return }
    New-Item -ItemType Directory -Force $ScreenshotDir | Out-Null
    Add-Type -AssemblyName System.Windows.Forms
    $size = [Windows.Forms.SystemInformation]::VirtualScreen.Size
    $bitmap = [Drawing.Bitmap]::new($size.Width, $size.Height)
    $g = [Drawing.Graphics]::FromImage($bitmap)
    $g.CopyFromScreen(0, 0, 0, 0, $size)
    $bitmap.Save((Join-Path (Resolve-Path $ScreenshotDir) "$name.png"))
    $g.Dispose(); $bitmap.Dispose()
}

function Get-Median($values) {
    $sorted = @($values | Sort-Object)
    if ($sorted.Count) { [Math]::Round($sorted[[int][Math]::Floor($sorted.Count / 2)], 1) }
}

try {
    $results = foreach ($viewer in $Viewers) {
        $exe = (Resolve-Path $viewer).Path
        $name = [IO.Path]::GetFileNameWithoutExtension($exe)

        # The first launch creates settings and fills the disk cache, so it is reported apart.
        $run = Start-Viewer $exe
        $firstLaunch = $run.Time
        if ($firstLaunch -lt 0) { Confirm-FirstRun $run.Process }
        Start-Sleep 2
        Save-Screenshot "$name-first"
        Stop-Viewer $run.Process

        $launchTimes = for ($i = 0; $i -lt $Launches; $i++) {
            $run = Start-Viewer $exe
            if ($run.Time -ge 0) { $run.Time }
            Stop-Viewer $run.Process
        }

        $run = Start-Viewer $exe
        Start-Sleep 2
        $run.Process.Refresh()
        $idle = $run.Process.PrivateMemorySize64 / 1MB
        [Probe]::Arrange($run.Process.Id)
        Start-Sleep 2
        $missed = 0
        $turns = for ($i = 1; $i -lt $Pages; $i++) {
            $watch = [Probe]::PressLeft()
            $time = [Probe]::WaitColor($run.Process.Id, $colors[$i % 3].Value, $watch, 5000)
            if ($time -ge 0) { $time } else { $missed++ }
            # A person looks at a page before turning it, which leaves time to prefetch.
            Start-Sleep -Milliseconds 700
        }
        Save-Screenshot "$name-last"
        $run.Process.Refresh()
        [pscustomobject]@{
            Viewer = $name
            'First launch ms' = if ($firstLaunch -ge 0) { [Math]::Round($firstLaunch, 1) } else { 'stopped by a dialog' }
            'Launch ms (median)' = Get-Median $launchTimes
            'Launches seen' = @($launchTimes).Count
            'Page turn ms (median)' = Get-Median $turns
            'Turns missed' = $missed
            'Private MB, 1 page' = [Math]::Round($idle, 1)
            'Private MB, all pages' = [Math]::Round($run.Process.PrivateMemorySize64 / 1MB, 1)
            'Working set MB' = [Math]::Round($run.Process.WorkingSet64 / 1MB, 1)
        }
        Stop-Viewer $run.Process
    }
    $results | Format-List
}
finally {
    Remove-Item -Recurse -Force $folder
}
