# Cherche du noir autour des îlots, avec un pilote qui sait rendre une fenêtre transparente, puis avec un qui ne sait pas.
# Vérifie aussi que la barre reçoit la souris et le clavier. Les seuls clics visent l'heure et la rangée d'onglets qui s'ouvre dessous.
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
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
    public static void Move(int x, int y) { SetCursorPos(x, y); }
    public static void Click(int x, int y) { SetCursorPos(x, y); System.Threading.Thread.Sleep(600); mouse_event(2, 0, 0, 0, IntPtr.Zero); System.Threading.Thread.Sleep(60); mouse_event(4, 0, 0, 0, IntPtr.Zero); }
    // Retire la transparence à la fenêtre OpenGL, comme le font certains pilotes.
    public static int Opaque() {
        int n = 0;
        EnumWindows((h, l) => { var s = new StringBuilder(64); GetWindowText(h, s, 64);
            if (s.ToString() == "Lucarne" && IsWindowVisible(h)) { var b = new Blur { flags = 1, on = false }; if (DwmEnableBlurBehindWindow(h, ref b) == 0) n++; } return true; }, IntPtr.Zero);
        return n;
    }
}
'@
$form = 'Add-Type -AssemblyName System.Windows.Forms; $f = New-Object Windows.Forms.Form; $f.FormBorderStyle = "None"; $f.BackColor = "White"; $f.StartPosition = "Manual"; $f.Bounds = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $f.Show(); $f.Hide(); [void]$f.ShowDialog()'
$white = Start-Process pwsh -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($form)))
Start-Sleep 5
$dir = "$env:APPDATA\lucarne"; $null = New-Item -ItemType Directory -Force $dir
$bad = 0
$r = [Windows.Forms.Screen]::PrimaryScreen.Bounds
function Shot($name) {
    $b = New-Object Drawing.Bitmap $r.Width, $r.Height
    [Drawing.Graphics]::FromImage($b).CopyFromScreen(0, 0, 0, 0, $b.Size)
    $b.Save("$Out\halo-$name.png")
    $b
}
# Points qui diffèrent entre deux images, dans une bande.
function Moved($a, $b, $top, $low) { $n = 0; for ($y = $top; $y -lt $low; $y += 4) { for ($x = 0; $x -lt $r.Width; $x += 4) { if ($a.GetPixel($x, $y) -ne $b.GetPixel($x, $y)) { $n++ } } }; $n }
function Say($ok, $what) { Write-Host ("{0} : {1}" -f $(if ($ok) { 'OK' } else { 'RATÉ' }), $what); if (-not $ok) { $script:bad++ } }
foreach ($split in 'false', 'true') {
    # Fixe, pour rester devant la fenêtre blanche ; thème clair, pour qu'aucun îlot ne soit noir.
    "{`"guide_seen`":true,`"layout_seen`":true,`"split`":$split,`"mode`":`"fixe`",`"pill_mode`":`"fixe`",`"theme`":`"clair`"}" | Set-Content "$dir\config.json"
    $p = Start-Process $Exe -PassThru
    Start-Sleep 7
    foreach ($driver in 'sain', 'opaque') {
        if ($driver -eq 'opaque') { Write-Host "fenêtres rendues opaques : $([Dwm]::Opaque())"; & $Exe hub; Start-Sleep 2 }
        $b = Shot "$split-$driver"
        $black = 0
        for ($y = 0; $y -lt $r.Height; $y += 2) { for ($x = 0; $x -lt $r.Width; $x += 2) { $c = $b.GetPixel($x, $y); if ($c.R + $c.G + $c.B -lt 24) { $black++ } } }
        Say ($black -lt 400) "deux barres $split, pilote $driver, $black points noirs"
        if ($driver -eq 'sain') {
            $rest = $b
            # Au repos, la barre fixe tient tout entière contre son bord.
            $n = 0; for ($y = 95; $y -lt 130; $y += 2) { for ($x = 0; $x -lt $r.Width; $x += 2) { if ($b.GetPixel($x, $y).G -lt 200) { $n++ } } }
            Say ($n -lt 20) "deux barres $split, la barre est à sa place ($n points égarés)"
        }
    }
    & $Exe close; Start-Sleep 2
    # Le clic sur l'heure mène aux Notifications : privées, elles emportent toute la barre hors des captures, l'heure comprise.
    [Dwm]::Click($r.Width / 2, 24); Start-Sleep 2
    $b = Shot "$split-prive"; $top = Moved $rest $b 0 50; $n = Moved $rest $b 120 340
    Say ($top -gt 50 -and $n -eq 0) "les notifications restent hors des captures (l'heure : $top points, le panneau : $n)"
    # L'onglet Journée, lui, se voit : la souris a bien ouvert l'encoche.
    [Dwm]::Click($r.Width / 2 - 190, 41); Start-Sleep 2
    $n = Moved $rest (Shot "$split-souris") 120 340
    Say ($n -gt 3000) "la souris sur l'heure ouvre l'encoche ($n points changés)"
    [Dwm]::Move($r.Width / 2, $r.Height - 200); & $Exe close; Start-Sleep 1; & $Exe search; Start-Sleep 2
    $empty = Shot "$split-recherche"
    [Windows.Forms.SendKeys]::SendWait('12*12'); Start-Sleep 2
    $n = Moved $empty (Shot "$split-clavier") 0 $r.Height
    Say ($n -gt 300) "la recherche reçoit le clavier ($n points changés)"
    & $Exe quit; Start-Sleep 2
    if (-not $p.HasExited) { $p.Kill() }
}
$white.Kill()
if ($bad) { throw "Raté : $bad essais" }
