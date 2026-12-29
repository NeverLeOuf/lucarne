# La barre des tâches de Windows revient toujours : Lucarne quittée, tuée net, ou relancée. Et les notifications restent permises.
param([Parameter(Mandatory)][string]$Exe)
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Barre {
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint p);
    [DllImport("shell32.dll")] static extern int SHQueryUserNotificationState(out int s);
    // Celle de l'Explorateur : Lucarne en ouvre une du même nom pour recevoir les icônes.
    public static string Etat() {
        for (IntPtr h = IntPtr.Zero; (h = FindWindowEx(IntPtr.Zero, h, "Shell_TrayWnd", null)) != IntPtr.Zero;) {
            uint p; GetWindowThreadProcessId(h, out p);
            try { if (System.Diagnostics.Process.GetProcessById((int)p).ProcessName == "explorer") return IsWindowVisible(h) ? "visible" : "cachée"; } catch (ArgumentException) { }
        }
        return "absente";
    }
    public static int Notifs() { int s; SHQueryUserNotificationState(out s); return s; }
}
'@
$bad = 0
function Say($ok, $what) { Write-Host ("{0} : {1}" -f $(if ($ok) { 'OK' } else { 'RATÉ' }), $what); if (-not $ok) { $script:bad++ } }
function Until($want, $seconds) { for ($i = 0; $i -lt $seconds * 10; $i++) { if ([Barre]::Etat() -eq $want) { return $true }; Start-Sleep -Milliseconds 100 }; $false }
# Reste ainsi pendant tout ce temps : une barre remise puis recachée est un raté.
function Holds($want, $seconds) { for ($i = 0; $i -lt $seconds * 20; $i++) { if ([Barre]::Etat() -ne $want) { return $false }; Start-Sleep -Milliseconds 50 }; $true }
function Gone { for ($i = 0; $i -lt 100; $i++) { if (-not (Get-Process lucarne -ErrorAction SilentlyContinue)) { return $true }; Start-Sleep -Milliseconds 100 }; $false }
$dir = "$env:APPDATA\lucarne"; $null = New-Item -ItemType Directory -Force $dir
'{"welcomed":true,"hints":false,"hide_taskbar":true}' | Set-Content "$dir\config.json"

Say (Until 'visible' 10) "au départ, la barre des tâches est là ($([Barre]::Etat()))"
$calm = [Barre]::Notifs()
foreach ($i in 1..5) {
    $p = Start-Process $Exe -PassThru
    Say (Until 'cachée' 20) "tour $i, Lucarne prend sa place"
    # Des instants différents : l'arrêt peut tomber en plein rangement.
    Start-Sleep -Milliseconds (300 * $i)
    if ($i -eq 5) { Start-Sleep 4; Say ([Barre]::Notifs() -eq $calm) "Windows permet toujours les notifications ($calm, puis $([Barre]::Notifs()))" }
    & $Exe quit
    Say ((Until 'visible' 5) -and (Holds 'visible' 2)) "tour $i, quittée, la barre revient et reste"
    Say (Gone) "tour $i, plus rien ne tourne"
}
$p = Start-Process $Exe -PassThru
$null = Until 'cachée' 20; Start-Sleep 3
$p.Kill()
Say (Until 'visible' 15) 'tuée net, la barre revient'
Say (Gone) 'la sentinelle est partie'

$p = Start-Process $Exe -PassThru
$null = Until 'cachée' 20; Start-Sleep 3
$p.Kill(); $p.WaitForExit()
$p = Start-Process $Exe -PassThru
Start-Sleep 5
Say (Holds 'cachée' 4) 'relancée aussitôt, l''ancienne sentinelle ne gêne pas'
& $Exe quit
Say (Until 'visible' 5) 'puis quittée, la barre revient'
if (-not $p.WaitForExit(5000)) { $p.Kill() }
if ($bad) { throw "Raté : $bad essais" }
