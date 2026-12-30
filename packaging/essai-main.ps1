# Dans ta main, sous un vrai Windows : un fichier fini dans Téléchargements, une image copiée, l'encoche toujours là.
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
function Check($what, $ok) { if (-not $ok) { throw "Raté : $what" }; Write-Host "OK : $what" }
function Bar { @(Get-Process lucarne -ErrorAction SilentlyContinue) }

if (-not (Bar).Count) {
    Start-Process $Exe | Out-Null
    Start-Sleep 8
}
Check 'la barre tourne avant Dans ta main' ((Bar).Count -ge 1)

$dl = Join-Path ([Environment]::GetFolderPath('UserProfile')) 'Downloads'
$null = New-Item -ItemType Directory -Force $dl
$drop = Join-Path $dl ("lucarne-essai-main-{0}.txt" -f $PID)
Set-Content -Path $drop -Value 'dans ta main' -Encoding utf8
Start-Sleep 3
Check 'le fichier de Téléchargements est encore là' (Test-Path $drop)
Check 'la barre tourne après le dépôt' ((Bar).Count -ge 1)

# Lucarne lit le presse-papiers Win32. WinForms passe par OLE, et OLE a refusé la copie sur la machine d'essai.
Add-Type -AssemblyName System.Drawing
Add-Type @'
using System;
using System.Runtime.InteropServices;
using System.Threading;
public static class Copie {
    [DllImport("user32.dll")] static extern bool OpenClipboard(IntPtr h);
    [DllImport("user32.dll")] static extern bool CloseClipboard();
    [DllImport("user32.dll")] static extern bool EmptyClipboard();
    [DllImport("user32.dll")] static extern IntPtr SetClipboardData(uint f, IntPtr h);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
    [DllImport("user32.dll")] static extern IntPtr GetOpenClipboardWindow();
    [DllImport("kernel32.dll")] static extern IntPtr GlobalAlloc(uint f, UIntPtr n);
    [DllImport("kernel32.dll")] static extern IntPtr GlobalLock(IntPtr h);
    [DllImport("kernel32.dll")] static extern bool GlobalUnlock(IntPtr h);
    [DllImport("kernel32.dll")] static extern IntPtr GlobalFree(IntPtr h);
    public static void Image(byte[] dib) {
        for (int i = 0; i < 40; i++) {
            if (!OpenClipboard(IntPtr.Zero)) { Thread.Sleep(50); continue; }
            IntPtr h = IntPtr.Zero;
            try {
                if (!EmptyClipboard()) throw new Exception("Le presse-papiers ne se vide pas.");
                h = GlobalAlloc(0x0002, (UIntPtr)dib.Length);
                if (h == IntPtr.Zero) throw new Exception("Pas assez de mémoire pour l'image.");
                IntPtr p = GlobalLock(h);
                if (p == IntPtr.Zero) throw new Exception("L'image ne se pose pas.");
                Marshal.Copy(dib, 0, p, dib.Length);
                GlobalUnlock(h);
                if (SetClipboardData(8, h) == IntPtr.Zero) throw new Exception("L'image n'entre pas dans le presse-papiers.");
                h = IntPtr.Zero;
                return;
            } finally {
                if (h != IntPtr.Zero) GlobalFree(h);
                CloseClipboard();
            }
        }
        var s = new System.Text.StringBuilder(128);
        GetClassName(GetOpenClipboardWindow(), s, 128);
        throw new Exception("Le presse-papiers reste pris" + (s.Length == 0 ? "." : " par " + s + "."));
    }
}
'@
$bmp = New-Object Drawing.Bitmap 8, 8
$g = [Drawing.Graphics]::FromImage($bmp)
$g.Clear([Drawing.Color]::SteelBlue)
$g.Dispose()
$ms = New-Object IO.MemoryStream
$bmp.Save($ms, [Drawing.Imaging.ImageFormat]::Bmp)
$bmp.Dispose()
$dib = $ms.ToArray()[14..($ms.Length - 1)]
$ms.Dispose()
$session = Join-Path ([IO.Path]::GetTempPath()) 'lucarne'
$before = @(Get-ChildItem $session -Filter 'clip-*.png' -ErrorAction SilentlyContinue | ForEach-Object FullName)
[Copie]::Image([byte[]]$dib)
$clips = @()
for ($i = 0; $i -lt 16 -and -not $clips.Count; $i++) {
    Start-Sleep -Milliseconds 500
    $clips = @(Get-ChildItem $session -Filter 'clip-*.png' -ErrorAction SilentlyContinue | Where-Object { $before -notcontains $_.FullName })
}
Check 'image copiée gardée pour la session' ($clips.Count -ge 1)
Check 'la barre tourne après la copie' ((Bar).Count -ge 1)

Remove-Item $drop -ErrorAction SilentlyContinue
