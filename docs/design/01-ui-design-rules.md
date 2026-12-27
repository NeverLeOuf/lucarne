# UI Design Rules (Socle projet — v2)

Fiche prête à coller dans un prompt, un `CLAUDE.md` ou des instructions de projet. À utiliser avec `design-system.css` (CSS pur) ou [shadcn/ui](https://ui.shadcn.com) (React / Next.js).

## 1. Stack de base (zéro doublon)

- **Composants React / Next.js** : [shadcn/ui](https://ui.shadcn.com) (code dans ton repo, stylé avec tes propres tokens).
- **Base CSS autonome** : `design-system.css` (tokens `--ds-*` et classes `ds-*`).
- **Landing / brand page** : [Hallmark](https://github.com/Nutlope/hallmark) pour structurer une page de marque sans tomber dans les templates génériques.
- **Relecture finale** : [Impeccable](https://impeccable.style) pour le passage de polish avant livraison.

## 2. Règles strictes pour l'agent

- Utilise uniquement des tokens sémantiques (`--ds-*` ou tes variables Tailwind/shadcn). Ne code jamais en dur de couleurs, espacements, tailles de police, rayons, ombres ou `z-index`.
- Suis le thème système clair/sombre (`data-theme="light" | "dark"` pour forcer) et vérifie le contraste dans les deux modes.
- **Espacement** : une seule échelle (`4, 8, 12, 16, 24, 32, 48, 64px`), multiples de `8px` pour le layout. Rapproche les éléments liés (`6–12px`), sépare les sections par de l'espace (`16–28px`) avant d'ajouter des bordures.
- **Typographie** : corps en `16px / 24px` (`rem`), graisses `400–700`, un seul `h1` par page, largeur de texte max `65ch`, chiffres tabulaires (`ds-tabular` / `tabular-nums`) pour toute donnée chiffrée.
- **Grille & responsive** : mobile-first, breakpoints à `600`, `840` et `1200px`, conteneur max `1296px`, zéro scroll horizontal.
- **Surfaces & profondeur** : privilégie des surfaces plates séparées par la teinte et des bordures fines. Réserve les ombres aux éléments surélevés ou flottants (modales, menus, popovers).
- **Rayons** : `8px` contrôles, `12px` cartes, `16px` dialogues, `full` pour les badges. Rayon imbriqué = rayon externe − marge interne.
- **Actions & formulaires** : au plus un bouton primaire par section, libellé par un verbe précis. Chaque champ a un `<label>` visible et chaque erreur une explication textuelle claire.
- **États obligatoires** : `default`, `hover`, `active`, `focus-visible`, `disabled`, `error`, plus états `loading`, `empty` et `success` sur les vues de données. Garde l'état sélectionné distinct du focus clavier.
- **Accessibilité (WCAG 2.2 AA)** : contraste `4.5:1` pour le texte, `3:1` pour le grand texte et les bordures de contrôles, navigation 100 % clavier, jamais d'information portée par la couleur seule. Cibles tactiles `44px` minimum (`48px` sur tactile).

## 3. Checklist anti-« AI slop » & self-review (avant de livrer)

1. **Swap test** : remplace les mots et icônes par ceux d'un autre secteur. Si le layout fonctionne encore tel quel, la hiérarchie est trop générique — retravaille la structure, pas la couleur d'accent.
2. **Freeze test** : fige l'interface à `0 %`, `35 %`, `70 %` et `100 %` d'une interaction. Chaque état doit rester lisible, sans chevauchement ni vide bizarre.
3. **Vire les tics IA** : pas de gradients violet/cyan par défaut, pas d'icône dans un carré coloré sur chaque carte, pas de badges sur chaque ligne, pas de cartes imbriquées à répétition, pas de lueur néon décorative. Une seule couleur d'accent vive par écran.
4. **Passe Impeccable** : vérifie l'alignement optique, la hiérarchie typographique, les états vides/erreur, le rendu mobile (`320–390px`) et desktop (`1440px`), et les deux thèmes clair/sombre.

## 4. Antisèche des classes `design-system.css`

| Usage | Classes principales |
|---|---|
| Layout | `ds-container` (`--sm`, `--md`, `--xl`, `--fluid`), `ds-stack`, `ds-cluster`, `ds-grid`, `ds-grid-auto`, `ds-grid-24` |
| Boutons | `ds-btn` + `--primary` / `--secondary` / `--ghost` / `--danger` ; `--sm` / `--md` / `--lg` / `--icon` / `--block` |
| Formulaires | `ds-form`, `ds-field`, `ds-label`, `ds-input`, `ds-select`, `ds-textarea`, `ds-help`, `ds-error` |
| Cartes & badges | `ds-card` (`--raised`, `--subtle`, `--interactive`), `ds-badge` / `ds-tag` (`--info`, `--success`, `--warning`, `--danger`, `--accent`) |
| Retours & états | `ds-alert`, `ds-banner`, `ds-toast`, `ds-empty`, `ds-skeleton`, `ds-spinner`, `ds-progress` |
| Tableaux & nav | `ds-table-wrap > ds-table` (`--dense`, `--striped`, `--hover`, `--sticky`), `ds-header`, `ds-nav`, `ds-tabs`, `ds-dialog`, `ds-drawer` |
| Densité | `data-density="compact"` ou `data-density="comfortable"` sur un conteneur |
