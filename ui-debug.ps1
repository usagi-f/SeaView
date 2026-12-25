Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Threading;
public static class U {
 [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
 [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, int d, UIntPtr e);
 [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
 [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
 [DllImport("user32.dll")] public static extern bool MoveWindow(IntPtr h, int x, int y, int w, int t, bool r);
 [DllImport("user32.dll", SetLastError=true)] static extern bool InitializeTouchInjection(uint n, uint mode);
 [DllImport("user32.dll", SetLastError=true)] static extern bool InjectTouchInput(int n, [In] TI[] c);
 [StructLayout(LayoutKind.Sequential)] public struct P { public int x, y; }
 [StructLayout(LayoutKind.Sequential)] public struct R { public int l,t,r,b; }
 [StructLayout(LayoutKind.Sequential)] public struct PI { public uint type, id, frame, flags; public IntPtr dev, hwnd; public P px, hi, pxr, hir; public uint time, hist; public int data; public uint keys; public ulong perf; public int btn; }
 [StructLayout(LayoutKind.Sequential)] public struct TI { public PI pi; public uint tf, tm; public R rc, rcr; public uint orient, pressure; }
 static bool init;
 static void Send(uint flags, params int[] xy) {
  if (!init) { if (!InitializeTouchInjection(4, 3)) Console.WriteLine("init touch " + Marshal.GetLastWin32Error()); init = true; }
  var c = new TI[xy.Length/2];
  for (int i=0;i<c.Length;i++) { c[i].pi.type=2; c[i].pi.id=(uint)i; c[i].pi.flags=flags; c[i].pi.px.x=xy[2*i]; c[i].pi.px.y=xy[2*i+1]; c[i].tm=0; }
  if (!InjectTouchInput(c.Length, c)) Console.WriteLine("inject " + flags.ToString("x") + " " + Marshal.GetLastWin32Error());
 }
 const uint DOWN=0x10006, UPD=0x20006, UP=0x40000;
 public static void Tap(int x,int y) { Send(DOWN,x,y); Thread.Sleep(40); Send(UP,x,y); Thread.Sleep(700); }
 public static void Swipe(int x,int y,int x2,int y2) { Send(DOWN,x,y); for(int i=1;i<=10;i++){Send(UPD,x+(x2-x)*i/10,y+(y2-y)*i/10);Thread.Sleep(15);} Send(UP,x2,y2); Thread.Sleep(700); }
 public static void Pinch(int x,int y,int r1,int r2,double a2) { Send(DOWN,x-r1,y,x+r1,y); for(int i=1;i<=20;i++){double a=a2*i/20,r=r1+(r2-r1)*i/20.0;int dx=(int)(r*Math.Cos(a)),dy=(int)(r*Math.Sin(a));Send(UPD,x-dx,y-dy,x+dx,y+dy);Thread.Sleep(15); if(i==20)Send(UP,x-dx,y-dy,x+dx,y+dy);} Thread.Sleep(900); }
 public static void HoldDown(int x,int y){ Send(DOWN,x,y); for(int i=0;i<16;i++){Thread.Sleep(50);Send(UPD,x,y);} }
 public static void HoldUp(int x,int y){ Send(UP,x,y); Thread.Sleep(500); }
}
'@
$Z=[UIntPtr]::Zero
function Key($k, $mod) { if ($mod) { [U]::keybd_event($mod,0,0,$Z) }; [U]::keybd_event($k,0,0,$Z); [U]::keybd_event($k,0,2,$Z); if ($mod) { [U]::keybd_event($mod,0,2,$Z) }; Start-Sleep -Milliseconds 700 }
function Title { $p.Refresh(); $p.MainWindowTitle }
function Shot($n) {
  $b = [Drawing.Bitmap]::new(800, 640); [Drawing.Graphics]::FromImage($b).CopyFromScreen(0,0,0,0,$b.Size)
  $t = [Drawing.Bitmap]::new($b, 480, 384)
  $m = [IO.MemoryStream]::new(); $t.Save($m, [Drawing.Imaging.ImageFormat]::Jpeg)
  "TITLE $n $(Title)"
  "IMG $n $([Convert]::ToBase64String($m.ToArray()))"
}
function Drag($x,$y,$x2,$y2,$mod) {
  [void][U]::SetCursorPos($x,$y); if ($mod) { [U]::keybd_event($mod,0,0,$Z) }
  [U]::mouse_event(2,0,0,0,$Z); 1..10 | % { [void][U]::SetCursorPos($x+($x2-$x)*$_/10, $y+($y2-$y)*$_/10); Start-Sleep -Milliseconds 15 }
  [U]::mouse_event(4,0,0,0,$Z); if ($mod) { [U]::keybd_event($mod,0,2,$Z) }; Start-Sleep -Milliseconds 900 }
New-Item -ItemType Directory comic | Out-Null
1..5 | % {
  $b = [Drawing.Bitmap]::new(3000, 4000); $g = [Drawing.Graphics]::FromImage($b)
  $g.Clear([Drawing.Color]::FromArgb(255, 60 + 25 * $_, 200 - 20 * $_, 140))
  $g.DrawString("$_", [Drawing.Font]::new('Arial', 900), [Drawing.Brushes]::White, 300, 300)
  $f=[Drawing.Font]::new('Arial', 40); 0..19 | % { $r=$_; 0..5 | % { $g.DrawString("r$r c$_ detail", $f, [Drawing.Brushes]::Black, $_*500, $r*200) } }
  $b.Save("comic/$_.png")
}
Remove-Item "$env:APPDATA/SeaView/settings.ini" -ErrorAction Ignore
New-Item -ItemType Directory "$env:APPDATA/SeaView" -Force | Out-Null; "slideshow_seconds=1`nlang=ja" | Set-Content "$env:APPDATA/SeaView/settings.ini"
$p = Start-Process target/release/seaview.exe comic -PassThru; Start-Sleep 3
[void][U]::MoveWindow($p.MainWindowHandle,0,0,800,640,$true); [void][U]::SetForegroundWindow($p.MainWindowHandle); Start-Sleep 1
Shot 01-start
[void][U]::SetCursorPos(400,250); [U]::keybd_event(0x11,0,0,$Z); 1..5 | % { [U]::mouse_event(0x800,0,0,120,$Z); Start-Sleep -Milliseconds 60 }; [U]::keybd_event(0x11,0,2,$Z); Start-Sleep 1; Shot 02-ctrl-wheel-zoom
Drag 400 300 550 420; Shot 03-dragged
Key 0x30 0x11; Shot 04-reset
Drag 600 300 500 480 0x10; Shot 05-shift-drag-rotated
Key 0x30 0x11; Drag 400 400 400 250 0x11; Shot 06-ctrl-drag-zoomed
Key 0x30 0x11; Key 0x52 0x11; Shot 07-rotate-right-fitted
Key 0x30 0x11; [void][U]::SetCursorPos(380,300); [U]::mouse_event(2,0,0,0,$Z); Start-Sleep 1; Shot 08-loupe
[U]::mouse_event(0x800,0,0,120,$Z);[U]::mouse_event(0x800,0,0,120,$Z);[U]::mouse_event(0x800,0,0,120,$Z);[U]::mouse_event(0x800,0,0,120,$Z); Start-Sleep 1; Shot 09-loupe-6x
[U]::mouse_event(4,0,0,0,$Z); Start-Sleep 1; Shot 10-loupe-closed-still-page-1
[U]::mouse_event(2,0,0,0,$Z);[U]::mouse_event(4,0,0,0,$Z); Start-Sleep 1; "TITLE click $(Title)"
[U]::mouse_event(8,0,0,0,$Z);[U]::mouse_event(16,0,0,0,$Z); Start-Sleep 1; "TITLE rightclick $(Title)"
[U]::mouse_event(8,0,0,0,$Z);[U]::mouse_event(0x800,0,0,120,$Z);Start-Sleep -Milliseconds 100;[U]::mouse_event(16,0,0,0,$Z); Start-Sleep 1; "TITLE right-wheel-zoom-stays $(Title)"
Key 0x30 0x11
[U]::Tap(100,300); "TITLE tap-left $(Title)"
[U]::Tap(700,300); "TITLE tap-right $(Title)"
[U]::Swipe(300,300,500,310); "TITLE swipe-right $(Title)"
[U]::Swipe(500,300,300,310); "TITLE swipe-left $(Title)"
[U]::Pinch(400,300,60,180,0); Shot 11-pinched
[U]::Swipe(300,300,450,400); Shot 12-touch-panned-same-page
Key 0x30 0x11; [U]::Pinch(400,300,150,150,1.57); Shot 13-two-finger-rotated
Key 0x30 0x11; [U]::HoldDown(350,300); Shot 14-touch-loupe; [U]::HoldUp(350,300); "TITLE after-hold $(Title)"
Key 0x7A; [U]::Tap(500,300); Start-Sleep 1; Shot 15-fullscreen-tap-slider; Key 0x1B
Key 0x74; Start-Sleep -Milliseconds 1500; "TITLE slideshow $(Title)"; Start-Sleep 5; "TITLE slideshow-end $(Title)"
Key 0x56 0x12; Shot 16-view-menu; Key 0x1B; Key 0x1B
$p.Refresh(); "TITLE alive $(-not $p.HasExited) private MB $([int]($p.PrivateMemorySize64/1MB))"
$p.Kill()
