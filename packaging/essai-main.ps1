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

Add-Type -AssemblyName System.Windows.Forms, System.Drawing
$bmp = New-Object Drawing.Bitmap 8, 8
$g = [Drawing.Graphics]::FromImage($bmp)
$g.Clear([Drawing.Color]::SteelBlue)
$g.Dispose()
[Windows.Forms.Clipboard]::SetImage($bmp)
$bmp.Dispose()
Start-Sleep 3
$session = Join-Path ([IO.Path]::GetTempPath()) 'lucarne'
$clips = @(Get-ChildItem $session -Filter 'clip-*.png' -ErrorAction SilentlyContinue)
Check 'image copiée gardée pour la session' ($clips.Count -ge 1)
Check 'la barre tourne après la copie' ((Bar).Count -ge 1)

Remove-Item $drop -ErrorAction SilentlyContinue
