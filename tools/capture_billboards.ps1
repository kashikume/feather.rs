# Takes the screenshots demo 26's billboards show: starts the test app (release build) on each
# demo, waits for it to settle, hides the HUD (H), captures the window's drawing area and closes
# the app. Then run tools/make_billboards.py to put them together.
#
#   cargo build -p testapp --release
#   powershell -ExecutionPolicy Bypass -File tools\capture_billboards.ps1
#   python tools\make_billboards.py
#
# The screenshots go to target\billboards\demo_<n>.png. The app's state.json (the demo shown
# last) is put back as it was afterwards. Don't use the mouse or keyboard while it runs: the
# window has to stay in front.

param(
    [int[]]$Demos = @(0, 6, 8, 10, 13, 14, 16, 17, 20, 22, 23, 25),
    [int]$Wait = 6
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root "target\release\testapp.exe"
$out = Join-Path $root "target\billboards"
New-Item -ItemType Directory -Force $out | Out-Null

Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
Add-Type @"
using System; using System.Runtime.InteropServices;
public class CaptureWindow {
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
    public struct RECT { public int L, T, R, B; }
    public struct POINT { public int X, Y; }
}
"@
[CaptureWindow]::SetProcessDPIAware() | Out-Null

$state = Join-Path $env:LOCALAPPDATA "FeatherTestApp\state.json"
$saved = if (Test-Path $state) { [System.IO.File]::ReadAllBytes($state) } else { $null }

try {
    foreach ($demo in $Demos) {
        $app = Start-Process -FilePath $exe -ArgumentList $demo -WorkingDirectory $root -PassThru
        Start-Sleep -Seconds $Wait
        $app.Refresh()
        $window = $app.MainWindowHandle
        [CaptureWindow]::SetForegroundWindow($window) | Out-Null
        Start-Sleep -Milliseconds 400
        [System.Windows.Forms.SendKeys]::SendWait("h")
        Start-Sleep -Seconds 1
        $rect = New-Object CaptureWindow+RECT
        [CaptureWindow]::GetClientRect($window, [ref]$rect) | Out-Null
        $origin = New-Object CaptureWindow+POINT
        [CaptureWindow]::ClientToScreen($window, [ref]$origin) | Out-Null
        $bitmap = New-Object System.Drawing.Bitmap $rect.R, $rect.B
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        $graphics.CopyFromScreen($origin.X, $origin.Y, 0, 0, $bitmap.Size)
        $file = Join-Path $out "demo_$demo.png"
        $bitmap.Save($file)
        $graphics.Dispose()
        $bitmap.Dispose()
        $app.CloseMainWindow() | Out-Null
        if (-not $app.WaitForExit(5000)) { $app.Kill() }
        "demo $demo -> $file ($($rect.R) x $($rect.B))"
    }
}
finally {
    if ($null -ne $saved) { [System.IO.File]::WriteAllBytes($state, $saved) }
}
