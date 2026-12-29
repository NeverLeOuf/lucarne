# Remet chaque ancienne panne, une par une : son essai doit échouer. Un garde-fou qui ne voit rien ne sert à rien.
$ErrorActionPreference = 'Stop'
$pannes = @(
    @('src/sys/win.rs', '|| refused(history)', '|| { refused(history); false }', 'mots_de_passe_jamais_retenus', 'mots de passe retenus'),
    @('src/sys/win.rs', '                    WIN.store(false, Relaxed)
                }
                let c =', '                }
                let c =', 'touche_win_jamais_coincee', 'touche Win coincée'),
    @('src/sys/win.rs', '!WIN.swap(true, Relaxed) || fresh', '!WIN.swap(true, Relaxed) || (fresh && false)', 'touche_win_jamais_coincee', 'premier appui muet'),
    @('src/sys/win.rs', 'b.1.take().filter(', 'b.1.filter(', 'bulle_de_volume_sans_toucher_alt_tab', 'bulle retouchée'),
    @('src/sys/win.rs', '(r.right - r.left) * 3 > GetSystemMetrics(SM_CXSCREEN)', 'false', 'bulle_de_volume_sans_toucher_alt_tab', 'Alt+Tab masqué, en largeur'),
    @('src/sys/win.rs', '(r.bottom - r.top) * 6 > GetSystemMetrics(SM_CYSCREEN)', 'false', 'bulle_de_volume_sans_toucher_alt_tab', 'Alt+Tab masqué, en hauteur'),
    @('src/sys/sheet_win.rs', 'super::win::polite(win);', '', 'envoi_a_windows', 'notifications coupées')
)
$bad = 0
foreach ($x in $pannes) {
    $file, $old, $new, $test, $what = $x
    $was = [IO.File]::ReadAllText("$PWD/$file")
    $text = $was.Replace("`r`n", "`n"); $old = $old.Replace("`r`n", "`n"); $new = $new.Replace("`r`n", "`n")
    if (-not $text.Contains($old)) { Write-Host "RATÉ : $what, le code a changé"; $bad++; continue }
    [IO.File]::WriteAllText("$PWD/$file", $text.Replace($old, $new))
    $out = cargo test --target x86_64-pc-windows-msvc -- $test 2>&1 | Out-String
    [IO.File]::WriteAllText("$PWD/$file", $was)
    # Un code qui ne compile pas n'est pas un essai qui voit la panne.
    if ($out -match "$test \.\.\. FAILED") { Write-Host "OK : $what, vu : $([regex]::Match($out, 'panicked at[^\n]*\n[^\n]*').Value)" }
    else { Write-Host "RATÉ : $what, pas vu"; Write-Host $out; $bad++ }
}
if ($bad) { throw "Raté : $bad pannes" }
# Le dernier essai a échoué exprès : son code de sortie ne doit pas passer pour le nôtre.
exit 0
