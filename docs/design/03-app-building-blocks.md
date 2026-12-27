# App Building Blocks & Assets (v1)

Complément court de `01-ui-design-rules.md` et `02-ui-motion-playbook.md`. Contient uniquement les **briques produit** (pour passer du prototype à une vraie app) et les **meilleurs favoris d'assets**, sans doublon avec le socle UI/motion.

## 1. Les 7 briques produit à brancher selon le besoin

Ne les installe pas toutes par défaut : ajoute uniquement celle que ton écran réclame. Si tu utilises [shadcn/ui](https://ui.shadcn.com), passe d'abord par ses wrappers intégrés pour **Sonner**, **cmdk** et **Recharts**.

| Besoin produit | Librairie | Note pratique |
|---|---|---|
| Toasts & notifications | [Sonner](https://github.com/emilkowalski/sonner) | Wrapper officiel shadcn/ui, empilement propre |
| Recherche rapide / `⌘K` | [cmdk](https://github.com/dip/cmdk) | Wrapper officiel shadcn/ui, navigation clavier native |
| Graphiques (barres, lignes, donuts) | [Recharts](https://github.com/recharts/recharts) | Wrapper officiel shadcn/ui (Charts) |
| Drag & drop / Kanban | [dnd kit](https://github.com/clauderic/dnd-kit) | Léger, accessible au clavier |
| Carrousel tactile | [Swiper](https://github.com/nolimits4web/swiper) | Ou Embla si tu restes 100 % sur le composant shadcn/ui |
| Cartes / itinéraires | [MapLibre GL JS](https://github.com/maplibre/maplibre-gl-js) | Open source, sans lock-in Mapbox |
| Terminal intégré | [xterm.js](https://github.com/xtermjs/xterm.js) | Pour outils dev, CLI web ou logs d'agents |

*(Pour les ponts de style CSS autonomes de Sonner, cmdk, Swiper et MapLibre, tu peux piocher dans `app-dev-design.css`.)*

## 2. Règles courtes d'intégration UI pour l'agent

- **Un seul langage visuel** : branche toujours ces librairies sur tes tokens sémantiques (`--ds-*` ou variables shadcn) pour éviter un widget qui jure avec le reste de l'app.
- **Toasts (Sonner)** : un message court et actionnable (avec *Annuler* si pertinent) ; n'utilise jamais un toast pour une erreur de formulaire bloquante.
- **Graphiques (Recharts)** : 1 à 4 séries max lisibles, chiffres tabulaires (`tabular-nums`), axes sobres, et toujours une légende ou un tooltip qui ne repose pas que sur la couleur.
- **Command palette (`cmdk`) & Drag-and-drop (`dnd kit`)** : garde des raccourcis clavier visibles, un focus net et une alternative clavier à chaque geste de glisser-déposer.
- **Vues de données** : prévois systématiquement les états `loading` (skeleton calé sur la géométrie finale), `empty` (action claire) et `error` (bouton réessayer).

## 3. Favoris d'inspiration & assets (à ouvrir uniquement quand tu bloques)

- **Footers** : [Footer Design](https://footer.design/) — références de pieds de page propres.
- **Fonds & textures** : [Backgrounds Supply](https://backgrounds.supply/) — arrière-plans subtils prêts à l'emploi.
- **Landing pages** : [Landdding](https://landdding.com/) — exemples de structures qui convertissent.
- **Icônes d'app** : [Iconly](https://iconly.design/) — sets cohérents quand tu sors de Lucide.
- **Annuaire de libs UI** : [Libraries.dev](https://libraries.dev/) — pour trouver une lib spécifique sans scroller X.
