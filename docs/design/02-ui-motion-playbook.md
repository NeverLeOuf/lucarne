# UI Motion & Interactions Playbook (v2)

Fiche courte prête à coller dans un projet. À utiliser avec `animation-system.css`, [Motion](https://github.com/motiondivision/motion), [Motion-Primitives](https://motion-primitives.com), les [skills d'Emil Kowalski](https://github.com/emilkowalski/skills) et [Open UI](https://github.com/21ar/open-ui) ([galerie](https://openui.lol)).

## 1. Prompt prêt à l'emploi — copier le motion d'une vraie app (Open UI)

À coller tel quel en remplaçant les deux crochets :

> Utilise la librairie Open UI (`github.com/21ar/open-ui`) comme référence de mouvement.
> 1. Lis `AI.md` et `index.json` dans ce repo.
> 2. Trouve les 3 enregistrements les plus proches de : **[décris l'interaction voulue, ex. « une bottom sheet avec ressort qui ouvre un sélecteur de forfait »]**.
> 3. Pour chacun, lis son guide et note le timing, l'easing, les valeurs de spring et l'ordre dans lequel les éléments bougent.
> 4. Implémente l'interaction dans ma stack : **[React + Motion / Next.js / CSS / SwiftUI]**.
> 5. Utilise mes propres composants, couleurs, icônes et textes : copie uniquement le mouvement, jamais le design de l'autre app.
> 6. Respecte `prefers-reduced-motion` et garde chaque animation sous 500 ms sauf indication contraire du guide.

## 2. Règles de feeling & conception (avant de coder)

Complète cette phrase avant de choisir une courbe d'easing :

> Quand l'utilisateur **___**, **___** passe de **___** à **___** parce que **___**, en laissant **___** visible.

- **Un seul mouvement principal par temps.** Ne cumule jamais rebond + glow + ripple + texte qui défile sur le même bouton.
- **Fréquence = sobriété** (règle Emil Kowalski) : plus une action est répétée par l'utilisateur, plus son animation doit être rapide et discrète (voire instantanée).
- **Interruption** : un clic rapide ou un retour arrière repart toujours de l'état visible actuel (jamais d'écran bloqué entre deux états).
- **Sorties** : plus courtes que les entrées, dans la direction du renvoi, sans stagger massif.

## 3. Timings & courbes de référence

| Type de mouvement | Durée | Comportement / courbe |
|---|---|---|
| Micro-interaction (clic, press) | `90–150 ms` | Compression légère (`scale: 0.97`), ancrée au contact |
| Petit état / sortie / feedback icône | `160–240 ms` | `cubic-bezier(.4, 0, .2, 1)` (exit / remplacement local) |
| Entrée standard / hover highlight | `240–320 ms` | `cubic-bezier(.22, .8, .2, 1)` (settle net, peu de rebond) |
| Grand panneau / onglet / tiroir | `350–480 ms` | Ancre visuelle partagée, déplacement mesuré |
| Stagger (listes / grilles) | `30–100 ms` | Plafonné à 12 éléments max |
| Moment hero rare | `≤ 800 ms` | Jamais sur une action fréquente |

Utilise des **springs** pour les gestes (drag, swipe) et les mouvements interruptibles ; `linear` uniquement pour les boucles continues.

## 4. Performance & accessibilité (non négociables)

- Anime uniquement **`transform`** (`translate`, `scale`, `rotate`) et **`opacity`** (compositor GPU). Évite `width`, `height`, `top`, `left`, `margin`, `padding` (exception : accordéon en `grid-template-rows`).
- Budget : `16.67 ms` par frame à 60 fps. Limite les flous (`blur`). Ajoute `will-change` juste avant l'animation et retire-le à la fin.
- Nettoie toujours les timers, observers et instances d'animation au démontage (`unmount`), et mets en pause les boucles hors écran ou onglet caché.
- **Reduced motion** : `animation-system.css` gère `@media (prefers-reduced-motion: reduce)` (entrées réduites en fondus de 120 ms, boucles stoppées). Côté JS/React, vérifie `matchMedia('(prefers-reduced-motion: reduce)')` ou `<MotionConfig reducedMotion="user">`. Ajoute un bouton pause pour toute animation auto de plus de 5 s.

## 5. Les seuls outils à retenir au quotidien

Choisis **une seule** librairie d'animation principale par projet :

| Besoin | Outil à prendre |
|---|---|
| Hover, entrées, skeletons, accordéons, reveals simples | **`animation-system.css`** (zéro dépendance) |
| UI interactive React / Next.js ou Vue (layout, springs, gestes) | **[Motion](https://github.com/motiondivision/motion)** (`motion/react`, `motion-v`) |
| Blocs micro-UI animés prêts à copier (React) | **[Motion-Primitives](https://motion-primitives.com)** |
| Effets hero / texte ponctuels pour une landing (React, à petites doses) | **[React Bits](https://reactbits.dev)** |
| Règles de feeling & micro-interactions | **[Skills d'Emil Kowalski](https://github.com/emilkowalski/skills)** |
| Vanilla JS, Svelte, timelines, tracés SVG ou scroll avancé | **[Anime.js](https://github.com/juliangarnier/anime)** |
| Micro-illustrations exportées d'After Effects | **[Lottie Web](https://github.com/airbnb/lottie-web)** |
