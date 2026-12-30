# Épingle une PNG sous un vrai Windows : la fenêtre reste devant, Échap la ferme après un clic.
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
function Check($what, $ok) { if (-not $ok) { throw "Raté : $what" }; Write-Host "OK : $what" }
function Bar { @(Get-Process lucarne -ErrorAction SilentlyContinue) }

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class PinWin {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindow(string c, string t);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern int GetWindowLong(IntPtr h, int i);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
    [DllImport("user32.dll")] public static extern void keybd_event(byte v, byte s, uint f, UIntPtr e);
    public struct RECT { public int L, T, R, B; }
    public const int GWL_EXSTYLE = -20;
    public const int TOPMOST = 0x8;
    public static void Click(int x, int y) {
        SetCursorPos(x, y); System.Threading.Thread.Sleep(80);
        mouse_event(2, 0, 0, 0, IntPtr.Zero); System.Threading.Thread.Sleep(40);
        mouse_event(4, 0, 0, 0, IntPtr.Zero);
    }
    public static void Escape() {
        keybd_event(0x1B, 0, 0, UIntPtr.Zero); System.Threading.Thread.Sleep(40);
        keybd_event(0x1B, 0, 2, UIntPtr.Zero);
    }
}
'@

if (-not (Bar).Count) {
    Start-Process $Exe | Out-Null
    Start-Sleep 8
}
Check 'la barre tourne avant Épingler' ((Bar).Count -ge 1)

$png = Join-Path ([IO.Path]::GetTempPath()) 'lucarne-essai-pin.png'
$bmp = New-Object Drawing.Bitmap 64, 48
$g = [Drawing.Graphics]::FromImage($bmp)
$g.Clear([Drawing.Color]::CornflowerBlue)
$g.Dispose()
$bmp.Save($png, [Drawing.Imaging.ImageFormat]::Png)
$bmp.Dispose()
[Windows.Forms.Clipboard]::SetImage([Drawing.Image]::FromFile($png))
Start-Sleep 2

$null = & $Exe 'search'
Start-Sleep 2
# « image » trouve aussi des fichiers : 64x48 ne désigne que l'image qu'on vient de copier.
[Windows.Forms.SendKeys]::SendWait('64x48')
Start-Sleep 1
[Windows.Forms.SendKeys]::SendWait('{ENTER}')
Start-Sleep 2

$h = [PinWin]::FindWindow('LucarneEpingle', $null)
Check 'fenêtre épinglée visible' ($h -ne [IntPtr]::Zero -and [PinWin]::IsWindowVisible($h))
$ex = [PinWin]::GetWindowLong($h, [PinWin]::GWL_EXSTYLE)
Check 'fenêtre toujours devant' (($ex -band [PinWin]::TOPMOST) -ne 0)

$r = New-Object PinWin+RECT
[void][PinWin]::GetWindowRect($h, [ref]$r)
[PinWin]::Click([int](($r.L + $r.R) / 2), [int](($r.T + $r.B) / 2))
Start-Sleep 1
[PinWin]::Escape()
Start-Sleep 1
$gone = [PinWin]::FindWindow('LucarneEpingle', $null)
Check 'Échap ferme l''image épinglée' ($gone -eq [IntPtr]::Zero -or -not [PinWin]::IsWindowVisible($gone))
Check 'la barre tourne après Épingler' ((Bar).Count -ge 1)
Remove-Item $png -ErrorAction SilentlyContinue
