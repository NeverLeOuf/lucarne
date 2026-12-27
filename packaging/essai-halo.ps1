# Cherche du noir autour des îlots, avec un pilote qui sait rendre une fenêtre transparente, puis avec un qui ne sait pas.
param([Parameter(Mandatory)][string]$Exe, [string]$Out = "$PWD")
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @'
using System; using System.Runtime.InteropServices; using System.Text;
public static class Dwm {
    [StructLayout(LayoutKind.Sequential)] struct Blur { public uint flags; public bool on; public IntPtr region; public bool max; }
    [DllImport("dwmapi.dll")] static extern int DwmEnableBlurBehindWindow(IntPtr h, ref Blur b);
    delegate bool Each(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    // Retire la transparence à la fenêtre OpenGL, comme le font certains pilotes.
    public static int Opaque() {
        int n = 0;
        EnumWindows((h, l) => { var s = new StringBuilder(64); GetWindowText(h, s, 64);
            if (s.ToString() == "Lucarne" && IsWindowVisible(h)) { var b = new Blur { flags = 1, on = false }; if (DwmEnableBlurBehindWindow(h, ref b) == 0) n++; } return true; }, IntPtr.Zero);
        return n;
    }
}
'@
$white = Start-Process pwsh -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-Command', 'Add-Type -AssemblyName System.Windows.Forms; $f = New-Object Windows.Forms.Form; $f.FormBorderStyle = "None"; $f.BackColor = "White"; $f.StartPosition = "Manual"; $f.Bounds = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $f.Add_Shown({ $f.Activate() }); [void]$f.ShowDialog()'
Start-Sleep 5
$dir = "$env:APPDATA\lucarne"; $null = New-Item -ItemType Directory -Force $dir
$bad = 0
foreach ($split in 'false', 'true') {
    # Fixe, pour rester devant la fenêtre blanche ; thème clair, pour qu'aucun îlot ne soit noir.
    "{`"guide_seen`":true,`"layout_seen`":true,`"split`":$split,`"mode`":`"fixe`",`"pill_mode`":`"fixe`",`"theme`":`"clair`"}" | Set-Content "$dir\config.json"
    $p = Start-Process $Exe -PassThru
    Start-Sleep 7
    foreach ($driver in 'sain', 'opaque') {
        if ($driver -eq 'opaque') { Write-Host "fenêtres rendues opaques : $([Dwm]::Opaque())"; & $Exe hub; Start-Sleep 2 }
        $r = [Windows.Forms.Screen]::PrimaryScreen.Bounds
        $b = New-Object Drawing.Bitmap $r.Width, $r.Height
        [Drawing.Graphics]::FromImage($b).CopyFromScreen(0, 0, 0, 0, $b.Size)
        $b.Save("$Out\halo-$split-$driver.png")
        $black = 0
        for ($y = 0; $y -lt $r.Height; $y += 2) { for ($x = 0; $x -lt $r.Width; $x += 2) { $c = $b.GetPixel($x, $y); if ($c.R + $c.G + $c.B -lt 24) { $black++ } } }
        $ok = $black -lt 400
        Write-Host ("{0} : deux barres {1}, pilote {2}, {3} points noirs" -f $(if ($ok) { 'OK' } else { 'HALO' }), $split, $driver, $black)
        if (-not $ok) { $bad++ }
    }
    & $Exe quit; Start-Sleep 2
    if (-not $p.HasExited) { $p.Kill() }
}
$white.Kill()
if ($bad) { throw "Raté : du noir autour des îlots dans $bad cas" }
