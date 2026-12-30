# Essaie l'installateur sur un vrai Windows : pose, mise à jour pendant que la barre tourne, retrait.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
$Setup = (Resolve-Path $Setup).Path
$dir = "$env:LOCALAPPDATA\Programs\Lucarne"
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Lucarne'
function Check($what, $ok) { if (-not $ok) { throw "Raté : $what" }; Write-Host "OK : $what" }
function Bar { @(Get-Process lucarne -ErrorAction SilentlyContinue) }
# « -Wait » attendrait aussi la barre que le programme a lancée, donc sans fin.
function Run($file, $options) {
    $p = Start-Process $file $options -PassThru
    $null = $p.Handle # sans quoi le code de sortie se perd
    if (-not $p.WaitForExit(60000)) { throw "Raté : $file $options ne rend pas la main" }
    $p.ExitCode
}
function Install($options) { Check "installateur $options" ((Run $Setup $options) -eq 0) }

Install @('/S')
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"').Matches[0].Groups[1].Value
Check 'programme posé' (Test-Path "$dir\lucarne.exe")
Check 'raccourci du menu Démarrer' (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Lucarne.lnk")
Check 'version annoncée à Windows' ((Get-ItemProperty $key).DisplayVersion -eq $version)
foreach ($file in "$dir\lucarne.exe", $Setup) {
    $i = (Get-Item $file).VersionInfo
    $say = "$($i.ProductName) $($i.ProductVersion), $($i.CompanyName)"
    Check "identité du fichier : $say" ($say -eq "Lucarne $version, NeverLeOuf")
    # SignPath n'est pas encore actif : on note l'état, sans faire échouer l'essai.
    $sig = Get-AuthenticodeSignature $file
    Write-Host "Signature Authenticode de $file : $($sig.Status) ($($sig.StatusMessage))"
}

# Pas de carte graphique ici : Mesa dessine à sa place. Rien de cela n'entre dans l'installateur.
$mesa = Join-Path ([IO.Path]::GetTempPath()) 'mesa.7z'
Invoke-WebRequest 'https://github.com/pal1000/mesa-dist-win/releases/download/26.3.3/mesa3d-26.3.3-release-msvc.7z' -OutFile $mesa
Check 'Mesa intact' ((Get-FileHash $mesa).Hash -eq '13e1eac06eae95235d9fc539479e76249aae620073db2a9f3724c25a4d92f48c')
$dlls = 'opengl32.dll', 'libgallium_wgl.dll'
7z e $mesa "-o$dir" -y ($dlls | ForEach-Object { "x64\$_" }) | Out-Null
$env:GALLIUM_DRIVER = 'llvmpipe'

$err = Join-Path ([IO.Path]::GetTempPath()) 'lucarne.txt'
$code = Run "$dir\lucarne.exe" '--version'
Check ('le programme se charge ({0:X8})' -f $code) ($code -eq 0)
$p = Start-Process "$dir\lucarne.exe" -RedirectStandardError $err -PassThru
$null = $p.Handle # sans quoi le code de sortie se perd
Start-Sleep 10
$before = Bar
if (-not $before.Count) {
    Write-Host ('Sortie : {0:X8}' -f $p.ExitCode)
    Get-Content $err
    Get-WinEvent -FilterHashtable @{ LogName = 'Application'; Level = 2 } -MaxEvents 5 -ErrorAction SilentlyContinue | Format-List TimeCreated, Message
}
Check 'la barre tourne' ($before.Count -ge 1)
$null = Run "$dir\lucarne.exe" 'hub'
Start-Sleep 2
Add-Type -AssemblyName System.Drawing, System.Windows.Forms
$r = [Windows.Forms.Screen]::PrimaryScreen.Bounds
$image = New-Object Drawing.Bitmap $r.Width, $r.Height
[Drawing.Graphics]::FromImage($image).CopyFromScreen(0, 0, 0, 0, $image.Size)
$image.Save("$PWD\windows.png")

# Comme le fait le bouton « Installer » des réglages.
Install @('/S', '/RELANCE')
Start-Sleep 5
$after = Bar
Check 'ancienne barre fermée' (-not ($after.Id | Where-Object { $before.Id -contains $_ }))
Check 'nouvelle barre lancée' ($after.Count -ge 1)
Check "rien ne reste de l'ancienne version" (-not (Test-Path "$dir\lucarne.old.exe"))
$null = Run "$dir\lucarne.exe" 'quit'
Start-Sleep 3
& "$PSScriptRoot\essai-halo.ps1" "$dir\lucarne.exe"
& "$PSScriptRoot\essai-depot.ps1" "$dir\lucarne.exe"
& "$PSScriptRoot\essai-main.ps1" "$dir\lucarne.exe"
& "$PSScriptRoot\essai-pin.ps1" "$dir\lucarne.exe"
# La barre tient encore opengl32.dll : Windows refuse de le retirer tant qu'elle tourne.
$null = Run "$dir\lucarne.exe" 'quit'
for ($i = 0; $i -lt 20 -and (Bar).Count; $i++) { Start-Sleep -Milliseconds 250 }
Check 'la barre s''arrête avant le retrait des DLL d''essai' (-not (Bar).Count)
$dlls | ForEach-Object { Remove-Item "$dir\$_" }

# L'installateur attend une copie de lui-même : on patiente jusqu'à la disparition du dossier.
$null = Run "$dir\uninstall.exe" '/S'
for ($i = 0; $i -lt 40 -and (Test-Path $dir); $i++) { Start-Sleep -Milliseconds 500 }
Check 'dossier retiré' (-not (Test-Path $dir))
Check 'entrée retirée' (-not (Test-Path $key))
