param(
    [int]$Wave = -1,
    [string]$Scene = "",
    [string]$Binary = "d:\projects\sona\target\debug\sona-desktop-gpui.exe"
)

$ErrorActionPreference = "Stop"

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$scenesPath = Join-Path $scriptDir "scenes.json"
$outGpuiDir = Join-Path $scriptDir "out\gpui"
New-Item -ItemType Directory -Force -Path $outGpuiDir | Out-Null

if (-not (Test-Path $Binary)) {
    throw "GPUI binary not found at $Binary. Run: cargo build -p sona-desktop-gpui --features driver"
}

Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;

public static class SonaWinCapture {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }

    [StructLayout(LayoutKind.Sequential)]
    public struct POINT { public int X, Y; }

    public delegate bool EnumWindowsProc(IntPtr hWnd, IntPtr lParam);

    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumWindowsProc lpEnumFunc, IntPtr lParam);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint lpdwProcessId);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT lpRect);
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr hWnd, out RECT lpRect);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr hWnd, ref POINT lpPoint);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint nFlags);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr hWnd, IntPtr hWndInsertAfter, int X, int Y, int cx, int cy, uint uFlags);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hWnd);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetWindowText(IntPtr hWnd, StringBuilder lpString, int nMaxCount);

    public static void EnablePerMonitorDpi() {
        // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
        SetProcessDpiAwarenessContext(new IntPtr(-4));
    }

    public static double GetScaleFactor(IntPtr hWnd) {
        uint dpi = GetDpiForWindow(hWnd);
        return dpi > 0 ? dpi / 96.0 : 1.0;
    }

    public static IntPtr FindWindowForProcess(int pid, int expectedWidth, int expectedHeight) {
        var candidates = new List<IntPtr>();
        EnumWindows((hWnd, lParam) => {
            uint winPid;
            GetWindowThreadProcessId(hWnd, out winPid);
            if ((int)winPid == pid && IsWindowVisible(hWnd)) {
                RECT cr;
                if (GetClientRect(hWnd, out cr)) {
                    int w = cr.Right - cr.Left;
                    int h = cr.Bottom - cr.Top;
                    if (w > 40 && h > 30) {
                        candidates.Add(hWnd);
                    }
                }
            }
            return true;
        }, IntPtr.Zero);

        if (candidates.Count == 0) return IntPtr.Zero;
        IntPtr best = candidates[0];
        int bestDelta = int.MaxValue;
        foreach (var hWnd in candidates) {
            RECT cr;
            GetClientRect(hWnd, out cr);
            int w = cr.Right - cr.Left;
            int h = cr.Bottom - cr.Top;
            int delta = Math.Abs(w - expectedWidth) + Math.Abs(h - expectedHeight);
            if (delta < bestDelta) {
                bestDelta = delta;
                best = hWnd;
            }
        }
        return best;
    }

    public static void EnsureClientSize(IntPtr hWnd, int logicalW, int logicalH) {
        double scale = GetScaleFactor(hWnd);
        int targetW = (int)Math.Round(logicalW * scale);
        int targetH = (int)Math.Round(logicalH * scale);
        RECT wr, cr;
        GetWindowRect(hWnd, out wr);
        GetClientRect(hWnd, out cr);
        int cw = cr.Right - cr.Left;
        int ch = cr.Bottom - cr.Top;
        if (cw == targetW && ch == targetH) return;
        int extraW = (wr.Right - wr.Left) - cw;
        int extraH = (wr.Bottom - wr.Top) - ch;
        // SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE
        SetWindowPos(hWnd, IntPtr.Zero, 0, 0, targetW + extraW, targetH + extraH, 0x0002 | 0x0004 | 0x0010);
    }

    public static bool CaptureClientPng(IntPtr hWnd, int logicalW, int logicalH, string outputPath) {
        RECT wr, cr;
        if (!GetWindowRect(hWnd, out wr) || !GetClientRect(hWnd, out cr)) return false;
        int ww = wr.Right - wr.Left;
        int wh = wr.Bottom - wr.Top;
        int cw = cr.Right - cr.Left;
        int ch = cr.Bottom - cr.Top;
        if (ww <= 0 || wh <= 0 || cw <= 0 || ch <= 0) return false;

        POINT pt = new POINT { X = 0, Y = 0 };
        ClientToScreen(hWnd, ref pt);
        int offX = Math.Max(0, pt.X - wr.Left);
        int offY = Math.Max(0, pt.Y - wr.Top);
        int cropW = Math.Min(cw, ww - offX);
        int cropH = Math.Min(ch, wh - offY);

        using (var fullBmp = new Bitmap(ww, wh, PixelFormat.Format32bppArgb)) {
            using (var g = Graphics.FromImage(fullBmp)) {
                IntPtr hdc = g.GetHdc();
                try {
                    PrintWindow(hWnd, hdc, 2); // PW_RENDERFULLCONTENT
                } finally {
                    g.ReleaseHdc(hdc);
                }
            }
            var cropRect = new Rectangle(offX, offY, cropW, cropH);
            using (var clientBmp = fullBmp.Clone(cropRect, PixelFormat.Format32bppArgb)) {
                if (cropW == logicalW && cropH == logicalH) {
                    clientBmp.Save(outputPath, ImageFormat.Png);
                } else {
                    using (var normBmp = new Bitmap(logicalW, logicalH, PixelFormat.Format32bppArgb)) {
                        using (var ng = Graphics.FromImage(normBmp)) {
                            ng.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.HighQualityBicubic;
                            ng.PixelOffsetMode = System.Drawing.Drawing2D.PixelOffsetMode.HighQuality;
                            ng.SmoothingMode = System.Drawing.Drawing2D.SmoothingMode.HighQuality;
                            ng.DrawImage(clientBmp, 0, 0, logicalW, logicalH);
                        }
                        normBmp.Save(outputPath, ImageFormat.Png);
                    }
                }
            }
        }
        return true;
    }
}
"@

[SonaWinCapture]::EnablePerMonitorDpi()

$manifest = Get-Content -Raw $scenesPath | ConvertFrom-Json
$scenes = @($manifest.scenes | Where-Object {
    ($Scene -eq "" -or $_.id -eq $Scene) -and ($Wave -lt 0 -or $_.wave -eq $Wave)
})

if ($scenes.Count -eq 0) {
    throw "No matching scenes found for Wave=$Wave Scene='$Scene'"
}

$mailboxDir = Join-Path ([System.IO.Path]::GetTempPath()) ("sona-gpui-parity-" + [Guid]::NewGuid().ToString("N"))
$fixtureDataDir = Join-Path $mailboxDir "data"
New-Item -ItemType Directory -Force -Path $fixtureDataDir | Out-Null

$requestPath = Join-Path $mailboxDir "request.json"
$ackPath = Join-Path $mailboxDir "ack.json"
$seedPath = Join-Path $scriptDir "fixtures\seed.json"

$psi = New-Object System.Diagnostics.ProcessStartInfo
$psi.FileName = $Binary
$psi.UseShellExecute = $false
$psi.EnvironmentVariables["SONA_VISUAL_SCENE_DIR"] = $mailboxDir
$psi.EnvironmentVariables["SONA_VISUAL_SEED_PATH"] = $seedPath
$psi.EnvironmentVariables["SONA_DATA_DIR"] = $fixtureDataDir
$psi.EnvironmentVariables["GPUI_KIT_DRIVER_SIZE"] = "1280x800"

Write-Host "[capture-gpui] Launching GPUI visual harness for $($scenes.Count) scenes..."
$proc = [System.Diagnostics.Process]::Start($psi)

try {
    $mainHwnd = [IntPtr]::Zero
    $deadline = (Get-Date).AddSeconds(20)
    while ((Get-Date) -lt $deadline) {
        if ($proc.HasExited) { throw "GPUI exited prematurely with code $($proc.ExitCode)" }
        $mainHwnd = [SonaWinCapture]::FindWindowForProcess($proc.Id, 1280, 800)
        if ($mainHwnd -ne [IntPtr]::Zero) { break }
        Start-Sleep -Milliseconds 120
    }
    if ($mainHwnd -eq [IntPtr]::Zero) {
        throw "Timed out waiting for GPUI window"
    }

    [SonaWinCapture]::EnsureClientSize($mainHwnd, 1280, 800)
    Start-Sleep -Milliseconds 250

    $seq = 0
    foreach ($sc in $scenes) {
        $seq++
        $vpW = if ($sc.viewport) { [int]$sc.viewport.width } else { [int]$manifest.defaultViewport.width }
        $vpH = if ($sc.viewport) { [int]$sc.viewport.height } else { [int]$manifest.defaultViewport.height }

        $reqObj = @{
            seq = $seq
            id = $sc.id
            theme = $sc.theme
            locale = $sc.locale
            mode = $sc.mode
            substate = $sc.substate
            width = $vpW
            height = $vpH
        }
        $reqJson = $reqObj | ConvertTo-Json -Compress
        $tmpReq = "$requestPath.tmp"
        $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
        [System.IO.File]::WriteAllText($tmpReq, $reqJson, $utf8NoBom)
        Move-Item -Force $tmpReq $requestPath

        $ackDeadline = (Get-Date).AddSeconds(8)
        $acked = $false
        while ((Get-Date) -lt $ackDeadline) {
            if (Test-Path $ackPath) {
                try {
                    $ack = Get-Content -Raw $ackPath | ConvertFrom-Json
                    if ($ack.seq -eq $seq) {
                        $acked = $true
                        break
                    }
                } catch {}
            }
            Start-Sleep -Milliseconds 30
        }
        if (-not $acked) {
            Write-Warning "[capture-gpui] Timed out waiting for ack on scene $($sc.id)"
            continue
        }

        Start-Sleep -Milliseconds 140
        $targetHwnd = [SonaWinCapture]::FindWindowForProcess($proc.Id, $vpW, $vpH)
        if ($targetHwnd -eq [IntPtr]::Zero) { $targetHwnd = $mainHwnd }
        [SonaWinCapture]::EnsureClientSize($targetHwnd, $vpW, $vpH)
        Start-Sleep -Milliseconds 80

        $outPng = Join-Path $outGpuiDir "$($sc.id).png"
        $ok = [SonaWinCapture]::CaptureClientPng($targetHwnd, $vpW, $vpH, $outPng)
        if ($ok) {
            Write-Host "  [gpui] $($sc.id) (${vpW}x${vpH})"
        } else {
            Write-Warning "  [gpui] FAILED capture for $($sc.id)"
        }
    }
} finally {
    if ($proc -and -not $proc.HasExited) {
        try { $proc.Kill() } catch {}
    }
    Remove-Item -Recurse -Force $mailboxDir -ErrorAction SilentlyContinue
}
