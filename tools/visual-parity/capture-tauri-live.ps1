param(
    [string]$Binary = "d:\projects\sona\target\debug\sona.exe",
    [string]$OutputPath = "d:\projects\sona\tools\visual-parity\out\live-tauri.png",
    [int]$Width = 1280,
    [int]$Height = 800
)

$ErrorActionPreference = "Stop"
if (-not (Test-Path $Binary)) {
    throw "Tauri binary not found at $Binary. Run: cargo build -p sona"
}

$outDir = Split-Path -Parent $OutputPath
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;

public static class TauriLiveCapture {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out RECT lpRect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hWnd, ref POINT lpPoint);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint nFlags);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);

    public static IntPtr FindMainWindow(int pid) {
        IntPtr found = IntPtr.Zero;
        EnumWindows((hWnd, lParam) => {
            uint wp; GetWindowThreadProcessId(hWnd, out wp);
            if ((int)wp == pid && IsWindowVisible(hWnd)) {
                RECT cr;
                if (GetClientRect(hWnd, out cr) && (cr.Right - cr.Left) > 400) {
                    found = hWnd; return false;
                }
            }
            return true;
        }, IntPtr.Zero);
        return found;
    }

    public static void Capture(IntPtr hWnd, int targetW, int targetH, string outPath) {
        RECT wr, cr;
        GetWindowRect(hWnd, out wr); GetClientRect(hWnd, out cr);
        int extraW = (wr.Right - wr.Left) - (cr.Right - cr.Left);
        int extraH = (wr.Bottom - wr.Top) - (cr.Bottom - cr.Top);
        SetWindowPos(hWnd, IntPtr.Zero, 0, 0, targetW + extraW, targetH + extraH, 0x0002 | 0x0004 | 0x0010);
        System.Threading.Thread.Sleep(250);
        GetWindowRect(hWnd, out wr); GetClientRect(hWnd, out cr);
        int ww = wr.Right - wr.Left, wh = wr.Bottom - wr.Top;
        int cw = cr.Right - cr.Left, ch = cr.Bottom - cr.Top;
        POINT pt = new POINT { X = 0, Y = 0 };
        ClientToScreen(hWnd, ref pt);
        int offX = Math.Max(0, pt.X - wr.Left), offY = Math.Max(0, pt.Y - wr.Top);
        using (var full = new Bitmap(ww, wh, PixelFormat.Format32bppArgb)) {
            using (var g = Graphics.FromImage(full)) {
                IntPtr hdc = g.GetHdc();
                try { PrintWindow(hWnd, hdc, 2); } finally { g.ReleaseHdc(hdc); }
            }
            using (var crop = full.Clone(new Rectangle(offX, offY, Math.Min(cw, ww - offX), Math.Min(ch, wh - offY)), PixelFormat.Format32bppArgb)) {
                crop.Save(outPath, ImageFormat.Png);
            }
        }
    }
}
"@

$proc = Start-Process -FilePath $Binary -PassThru
try {
    $hwnd = [IntPtr]::Zero
    $deadline = (Get-Date).AddSeconds(20)
    while ((Get-Date) -lt $deadline) {
        $hwnd = [TauriLiveCapture]::FindMainWindow($proc.Id)
        if ($hwnd -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 200
    }
    if ($hwnd -eq [IntPtr]::Zero) { throw "Timed out waiting for live Tauri window" }
    Start-Sleep -Seconds 2
    [TauriLiveCapture]::Capture($hwnd, $Width, $Height, $OutputPath)
    Write-Host "[capture-tauri-live] Saved $OutputPath"
} finally {
    if ($proc -and -not $proc.HasExited) { try { $proc.Kill() } catch {} }
}
