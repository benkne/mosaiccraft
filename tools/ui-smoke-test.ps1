# Starts the app with the sample mosaic, draws with the mouse and takes screenshots.
# Usage: powershell -File tools\ui-smoke-test.ps1 <exe> <output folder>
param([string]$Exe, [string]$Out)
$code = @'
using System; using System.Runtime.InteropServices;
public class U {
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
  [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, int dx, int dy, uint d, IntPtr e);
  [DllImport("user32.dll")] public static extern void keybd_event(byte k, byte s, uint f, IntPtr e);
  public struct RECT { public int L, T, R, B; }
}
'@
Add-Type -TypeDefinition $code
Add-Type -AssemblyName System.Drawing
[U]::SetProcessDPIAware() | Out-Null
New-Item -ItemType Directory -Force $Out | Out-Null
$p = Start-Process -FilePath $Exe -ArgumentList '--sample' -PassThru
Start-Sleep 4
$h = $p.MainWindowHandle
[U]::SetForegroundWindow($h) | Out-Null
Start-Sleep -Milliseconds 500
$r = New-Object U+RECT; [U]::GetWindowRect($h, [ref]$r) | Out-Null

function Save-Shot($name) {
  $bmp = New-Object System.Drawing.Bitmap ($r.R - $r.L), ($r.B - $r.T)
  $g = [System.Drawing.Graphics]::FromImage($bmp)
  $g.CopyFromScreen($r.L, $r.T, 0, 0, $bmp.Size)
  $bmp.Save((Join-Path $Out "$name.png")); $g.Dispose(); $bmp.Dispose()
}
function Set-Pointer($x, $y) { [U]::SetCursorPos($r.L + $x, $r.T + $y) | Out-Null; Start-Sleep -Milliseconds 15 }
function Invoke-MouseDown { [U]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 40 }
function Invoke-MouseUp { [U]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 120 }
function Invoke-ClickAt($x, $y) { Set-Pointer $x $y; Invoke-MouseDown; Invoke-MouseUp }
function Invoke-Key($vk) { [U]::keybd_event($vk, 0, 0, [IntPtr]::Zero); Start-Sleep -Milliseconds 30; [U]::keybd_event($vk, 0, 2, [IntPtr]::Zero); Start-Sleep -Milliseconds 150 }

# The canvas spans roughly the middle of the window; work in fractions of the window size.
$W = $r.R - $r.L; $H = $r.B - $r.T
function FX($f) { [int]($W * $f) }
function FY($f) { [int]($H * $f) }

# 1. Draw a curving row (the Rows tool is the default).
Set-Pointer (FX 0.15) (FY 0.45); Invoke-MouseDown
for ($i = 0; $i -le 60; $i++) { $t = $i / 60.0; Set-Pointer (FX (0.15 + 0.45 * $t)) (FY (0.45 + 0.12 * [Math]::Sin($t * 6.28))) }
Invoke-MouseUp
Start-Sleep -Milliseconds 400
Save-Shot "1-drawn"

# 2. Select tool (S), click the new row, see its handles and the inspector.
Invoke-Key 0x53
Invoke-ClickAt (FX 0.375) (FY 0.45)
Start-Sleep -Milliseconds 400
Save-Shot "2-selected"

# 3. Undo (Ctrl+Z) to check the history.
[U]::keybd_event(0x11, 0, 0, [IntPtr]::Zero); Invoke-Key 0x5A; [U]::keybd_event(0x11, 0, 2, [IntPtr]::Zero)
Start-Sleep -Milliseconds 400
Save-Shot "3-undone"

# 4. Areas tool (A), drag an ellipse, then Fill tool (F) and click inside it.
Invoke-Key 0x41
Set-Pointer (FX 0.55) (FY 0.55); Invoke-MouseDown
for ($i = 0; $i -le 20; $i++) { $t = $i / 20.0; Set-Pointer (FX (0.55 + 0.15 * $t)) (FY (0.55 + 0.25 * $t)) }
Invoke-MouseUp
Invoke-Key 0x46
Invoke-ClickAt (FX 0.625) (FY 0.675)
Start-Sleep -Milliseconds 800
Save-Shot "4-filled"

$alive = -not $p.HasExited
Stop-Process -Id $p.Id -ErrorAction SilentlyContinue
"app was running until the end: $alive"
