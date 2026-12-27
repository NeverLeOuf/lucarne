# Un vrai glisser-déposer sous Windows : l'encoche s'ouvre dès qu'il commence, reçoit le fichier, et s'efface s'il finit ailleurs.
# Une fenêtre d'essai donne un fichier ou du texte ; la souris est simulée, jamais au-dessus d'un bouton de Lucarne.
param([Parameter(Mandatory)][string]$Exe, [string]$Out = "$PWD")
$ErrorActionPreference = 'Stop'
$Exe = (Resolve-Path $Exe).Path
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
Add-Type @'
using System; using System.Runtime.InteropServices;
public static class Souris {
    [DllImport("user32.dll")] static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, uint d, IntPtr e);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(long p);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr h, System.Text.StringBuilder s, int n);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr FindWindow(string c, string t);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] static extern short GetAsyncKeyState(int k);
    delegate void Evt(IntPtr k, uint e, IntPtr h, int o, int c, uint t, uint m);
    [DllImport("user32.dll")] static extern IntPtr SetWinEventHook(uint a, uint b, IntPtr m, Evt f, uint p, uint t, uint g);
    [DllImport("user32.dll")] static extern int GetMessage(byte[] m, IntPtr h, uint a, uint b);
    [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint t, ref Gui g);
    [StructLayout(LayoutKind.Sequential)] struct Gui { public int n, f; public IntPtr active, focus, capture, menu, move, caret; public int a, b, c, d; }
    static readonly System.Collections.Generic.List<string> Seen = new System.Collections.Generic.List<string>();
    static Evt Keep;
    static string Class(IntPtr h) { var s = new System.Text.StringBuilder(99); GetClassName(h, s, 99); return s.ToString(); }
    /// Garde les évènements que la barre écoute pour deviner un glisser.
    public static void Ecoute() {
        Keep = (k, e, h, o, c, t, m) => { if (o != -9) lock (Seen) Seen.Add(e.ToString("x") + " " + Class(h)); };
        var th = new System.Threading.Thread(() => {
            SetWinEventHook(8, 15, IntPtr.Zero, Keep, 0, 0, 0); SetWinEventHook(0x8000, 0x8002, IntPtr.Zero, Keep, 0, 0, 0);
            var b = new byte[64]; while (GetMessage(b, IntPtr.Zero, 0, 0) > 0) { }
        });
        th.IsBackground = true; th.Start();
    }
    static int X, Y;
    /// Ce que Windows voit à cet instant : la fenêtre sous la souris, le bouton, la petite image du glisser.
    public static string Vu() {
        var s = Class(WindowFromPoint(((long)Y << 32) | (uint)X));
        var d = FindWindow("SysDragImage", null);
        var g = new Gui(); g.n = Marshal.SizeOf(typeof(Gui)); GetGUIThreadInfo(0, ref g);
        string v; lock (Seen) { v = string.Join(", ", Seen); Seen.Clear(); }
        return "souris tenue par " + Class(g.capture) + ", évènements [" + v + "], sous la souris " + s + ", bouton " + (GetAsyncKeyState(1) < 0) + ", image " + (d != IntPtr.Zero) + " " + IsWindowVisible(d);
    }
    public static void To(int x, int y) {
        for (int i = 1; i <= 25; i++) { SetCursorPos(X + (x - X) * i / 25, Y + (y - Y) * i / 25); mouse_event(1, 0, 0, 0, IntPtr.Zero); System.Threading.Thread.Sleep(16); }
        X = x; Y = y;
    }
    public static void Down() { mouse_event(2, 0, 0, 0, IntPtr.Zero); }
    public static void Up() { mouse_event(4, 0, 0, 0, IntPtr.Zero); }
}
'@
$dir = "$env:APPDATA\lucarne"; $null = New-Item -ItemType Directory -Force $dir
'{"welcomed":true,"hints":false,"split":false,"mode":"fixe","theme":"clair","hub_hover":false}' | Set-Content "$dir\config.json"
$image = Join-Path ([IO.Path]::GetTempPath()) 'photo.png'
Copy-Item assets\essai-lecture.png $image -Force
$got = Join-Path ([IO.Path]::GetTempPath()) 'recu.txt'
$log = Join-Path ([IO.Path]::GetTempPath()) 'source.txt'
Remove-Item $log -ErrorAction SilentlyContinue
# La source : le bouton gauche enfoncé donne le fichier à gauche, du texte à droite.
$form = @'
Add-Type -AssemblyName System.Windows.Forms, System.Drawing
function Note($t) { Add-Content 'JOURNAL' "$(Get-Date -Format ss.fff) $t" }
$f = New-Object Windows.Forms.Form; $f.StartPosition = 'Manual'; $f.Bounds = '100,400,600,300'; $f.Text = 'Source'; $f.TopMost = $true; $f.BackColor = 'Orange'; $f.AllowDrop = $true
$f.Add_DragEnter({ $_.Effect = 'Copy' })
$f.Add_DragDrop({ $_.Data.GetData('FileDrop') | Set-Content 'RECU' })
$f.Add_Shown({ $f.Activate() })
$f.Add_MouseDown({
    Note "enfoncé $($_.X)"
    try {
    $d = New-Object Windows.Forms.DataObject
    if ($_.X -lt 300) { $l = New-Object Collections.Specialized.StringCollection; [void]$l.Add('IMAGE'); $d.SetFileDropList($l) } else { $d.SetText('Un texte glissé') }
    $b = New-Object Drawing.Bitmap 48, 48
    Note "fini $($f.DoDragDrop($d, 'Copy', $b, (New-Object Drawing.Point 8, 8), $true))"
    } catch { Note "erreur $_" }
})
[void]$f.ShowDialog()
'@.Replace('IMAGE', $image).Replace('JOURNAL', $log).Replace('RECU', $got)
# Pas de « -WindowStyle Hidden » : Windows cacherait aussi la fenêtre d'essai, et la souris ne tiendrait rien.
$source = Start-Process pwsh -PassThru -NoNewWindow -ArgumentList '-NoProfile', '-STA', '-EncodedCommand', ([Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($form)))
Start-Sleep 5
[Souris]::Ecoute()
# D'abord sans Lucarne : si rien n'est tenu ici, c'est l'essai qui est faux, pas la barre.
[Souris]::To(250, 560); [Souris]::Down(); [Souris]::Up(); Start-Sleep 2
[Souris]::Down(); Start-Sleep 1; [Souris]::To(300, 620); Start-Sleep 1
Write-Host "Sans Lucarne : $([Souris]::Vu())"
[Souris]::Up(); Start-Sleep 1
$p = Start-Process $Exe -PassThru -RedirectStandardError "$Out\depot-erreurs.txt"
Start-Sleep 8
$r = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$mid = [int]($r.Width / 2)
$bad = 0
function Say($ok, $what) { Write-Host ("{0} : {1}" -f $(if ($ok) { 'OK' } else { 'RATÉ' }), $what); if (-not $ok) { $script:bad++ } }
function Shot($name) {
    $b = New-Object Drawing.Bitmap $r.Width, $r.Height
    [Drawing.Graphics]::FromImage($b).CopyFromScreen(0, 0, 0, 0, $b.Size)
    $b.Save("$Out\depot-$name.png")
    $b
}
# Points qui diffèrent sous la barre, là où l'encoche s'ouvre.
function Moved($a, $b) { $n = 0; for ($y = 70; $y -lt 130; $y += 2) { for ($x = $mid - 190; $x -lt $mid + 190; $x += 2) { if ($a.GetPixel($x, $y) -ne $b.GetPixel($x, $y)) { $n++ } } }; $n }
[Souris]::To(250, 560)
# Un clic d'abord : la fenêtre d'essai passe devant avant l'image de référence.
[Souris]::Down(); [Souris]::Up(); Start-Sleep 5
$rest = Shot 'repos'
$c = $rest.GetPixel(400, 600); Say ($c.R -gt 200 -and $c.B -lt 60) "la fenêtre d'essai se voit ($($c.Name))"
[Souris]::Down(); [Souris]::To(300, 620); Start-Sleep 2
Write-Host "Avec Lucarne : $([Souris]::Vu())"
$n = Moved $rest (Shot 'commence'); Say ($n -gt 1500) "un glisser commence loin d'elle, l'encoche s'ouvre ($n points)"
[Souris]::Up(); Start-Sleep 3
$n = Moved $rest (Shot 'annule'); Say ($n -lt 100) "lâché ailleurs, elle s'efface ($n points)"
[Souris]::To(250, 560); [Souris]::Down(); [Souris]::To($mid, 90); Start-Sleep 1
$null = Shot 'dessus'
Write-Host "Sur l'encoche : $([Souris]::Vu())"
[Souris]::Up(); Start-Sleep 3
$null = Shot 'image'
$store = Get-ChildItem $env:APPDATA, $env:LOCALAPPDATA -Recurse -Filter '*.json' -ErrorAction SilentlyContinue | Where-Object { $_.FullName -match 'lucarne' -and (Select-String -Path $_ -SimpleMatch 'photo.png' -Quiet) }
Say ([bool]$store) 'le fichier lâché rejoint la réserve'
# Dans l'autre sens : la vignette du panneau, tirée jusqu'à la fenêtre d'essai.
Remove-Item $got -ErrorAction SilentlyContinue
[Souris]::To($mid - 228, 56); Start-Sleep 1
[Souris]::Down(); [Souris]::To(300, 560); Start-Sleep 1
$null = Shot 'sort'
Write-Host "Hors de l'encoche : $([Souris]::Vu())"
[Souris]::Up(); Start-Sleep 2
Say ((Test-Path $got) -and (Get-Content $got) -match 'photo.png') "tiré hors de l'encoche, le fichier arrive dans une autre application"
[Souris]::To(650, 700); [Souris]::To(600, 560); Start-Sleep 6
[Souris]::Down(); [Souris]::To($mid, 90); Start-Sleep 1; [Souris]::Up(); Start-Sleep 2
$n = Moved $rest (Shot 'texte'); Say ($n -gt 1500) "le texte lâché reste dans l'encoche ($n points)"
[Souris]::To(650, 700)
& $Exe quit; Start-Sleep 2
foreach ($x in $p, $source) { if (-not $x.HasExited) { $x.Kill() } }
if ($bad) { Get-Content $log, "$Out\depot-erreurs.txt" -ErrorAction SilentlyContinue | Write-Host }
if ($bad) { throw "Raté : $bad essais" }
