# Lucarne

Barre, recherche et outils de bureau en un seul binaire Rust, pour Linux (KDE Wayland) et Windows. Le `README.md` décrit toutes les fonctions et tient les limites à jour. Répondre en français.

## Intention
« Faire ce que Windows 11 aurait dû être » : fluide, dynamique, utile, léger, beau. À terme, remplacer la barre KDE du bas.

## Règles
- Lisibilité d'abord : des mots plutôt que des icônes muettes, taille réglable, guide des raccourcis.
- Pas de chiffres système affichés en permanence : ils vivent dans l'onglet Système de l'encoche.
- La barre ne réserve pas le haut de l'écran et ne gêne pas les onglets des navigateurs.
- Clavier AZERTY : Meta+1 est en fait Meta+&.
- Bureaux virtuels : garder simple.
- Dans les tests, ne jamais simuler de clic sur Terminer, Pause ou Veille : ils agissent sur la vraie machine.
- Mettre à jour les limites du README à chaque changement, et dire si une version n'est pas encore installée.

## Commandes
- `cargo test`, `cargo build --release`
- Windows : `cargo check --target x86_64-pc-windows-gnu` pour vérifier depuis Linux. Le programme qui en sort plante sur un vrai Windows : celui qu'on distribue est compilé par GitHub en `x86_64-pc-windows-msvc`.
- Publier : changer `version` dans `Cargo.toml` ; la fusion dans `main` fabrique et publie l'AppImage et le setup (`.github/workflows/version.yml`).
- `./install.sh` après chaque compilation, sur le PC de l'utilisateur.

## État
Linux essayé pour de vrai ; Windows : ouverture et setup essayés par GitHub (`packaging/essai-setup.ps1`), jamais sur un vrai PC. Le cloud n'a ni KDE ni carte graphique : y vérifier compilation et tests, puis laisser les essais visuels et la mesure de consommation au PC.
