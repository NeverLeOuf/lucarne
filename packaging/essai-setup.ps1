# Essaie l'installateur sur un vrai Windows : pose, mise à jour pendant que la barre tourne, retrait.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
$Setup = (Resolve-Path $Setup).Path
$dir = "$env:LOCALAPPDATA\Programs\Lucarne"
$key = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\Lucarne'
function Check($what, $ok) { if (-not $ok) { throw "Raté : $what" }; Write-Host "OK : $what" }
function Bar { @(Get-Process lucarne -ErrorAction SilentlyContinue) }
function Install($options) { $p = Start-Process $Setup $options -Wait -PassThru; Check "installateur $options" ($p.ExitCode -eq 0) }

Install @('/S')
$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.*)"').Matches[0].Groups[1].Value
Check 'programme posé' (Test-Path "$dir\lucarne.exe")
Check 'raccourci du menu Démarrer' (Test-Path "$env:APPDATA\Microsoft\Windows\Start Menu\Programs\Lucarne.lnk")
Check 'version annoncée à Windows' ((Get-ItemProperty $key).DisplayVersion -eq $version)

# Sans carte graphique, la barre peut refuser de s'ouvrir ici : on le dit, sans en faire un échec de l'installateur.
Start-Process "$dir\lucarne.exe"
Start-Sleep 8
$before = Bar
if ($before.Count) {
    Write-Host "OK : la barre tourne"
    Install @('/S', '/RELANCE')
    Start-Sleep 5
    $after = Bar
    Check 'ancienne barre fermée' (-not ($after.Id | Where-Object { $before.Id -contains $_ }))
    Check 'nouvelle barre lancée' ($after.Count -ge 1)
} else {
    Write-Host '::warning::La barre ne démarre pas sur cette machine : mise à jour en marche non essayée.'
    Install @('/S')
}

# L'installateur attend une copie de lui-même : on patiente jusqu'à la disparition du dossier.
Start-Process "$dir\uninstall.exe" '/S' -Wait
for ($i = 0; $i -lt 40 -and (Test-Path $dir); $i++) { Start-Sleep -Milliseconds 500 }
Check 'dossier retiré' (-not (Test-Path $dir))
Check 'entrée retirée' (-not (Test-Path $key))
