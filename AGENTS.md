# Lucarne

Barre, recherche et outils de bureau en un seul binaire Rust, pour Linux (KDE Plasma 6 Wayland) et Windows 11. Le `README.md` décrit toutes les fonctions et tient les limites à jour. **Répondre en français.**

## 0. Règle d'or : « Apple HIG / Zéro devinette » (permanente, obligatoire)
Avant d'écrire la moindre ligne, tout agent raisonne comme un *Principal Product Designer* chez Apple. **Avant chaque commit**, il répond à ces quatre questions ; un seul « non » et le travail est à reprendre, pas à livrer :
1. **Le test du « non-initié »** : quelqu'un qui n'a jamais lu de documentation comprend-il immédiatement comment connecter ou utiliser la fonction, uniquement par les mots choisis, les micro-animations et l'interface ? Si non, l'UX est à refaire.
2. **Zéro impasse, zéro promesse menteuse** : ne jamais proposer une action qui échoue en silence, ou qui reste en lecture seule sans l'expliquer. Une source en lecture seule (un lien `.ics`) dit tout de suite pourquoi, et propose la vraie connexion dans les deux sens (CalDAV) ou l'action native.
3. **Des mots et des micro-animations qui guident** : aucun terme technique à l'écran. Des verbes d'action précis, des aperçus en direct, et des animations qui montrent physiquement d'où vient et où va chaque élément (dans le respect de `prefers-reduced-motion` et de la sobriété de `docs/design/02-ui-motion-playbook.md`).
4. **Simulation d'usage réel** : avant de livrer, dérouler le parcours complet d'une personne sur son PC (erreur de saisie, annulation, suppression, déconnexion, reconnexion, coupure réseau) et corriger les frictions en amont, sans attendre son retour.

## 0 bis. Constitution Produit — « Outils pour Créateurs » (permanente, obligatoire)
La même que dans les consignes globales : elle vaut pour tous les produits. Elle passe avant toute idée de fonction ou de réglage.

1. **Zéro bidouille, 100 % Flow :** Mes produits sont conçus pour des créateurs qui veulent produire, pas passer leur journée à régler leur environnement. Chaque option de configuration supplémentaire est une défaite de design : privilégie toujours le comportement évident par défaut.
2. **Contraintes libératrices (façon Apple / Linear / Raycast) :** Une interface doit réduire la charge cognitive, jamais exposer la tuyauterie technique. Si une fonctionnalité oblige l'utilisateur à réfléchir à comment l'outil fonctionne, elle est mal conçue.
3. **Protection sacrée de l'attention :** Aucun pop-up, aucune alerte, aucun menu ne doit briser le flux créatif (plein écran, écriture, musique, code) sauf urgence critique choisie par l'utilisateur.
4. **Légèreté & Silence :** Un outil de créateur est invisible tant qu'on n'en a pas besoin, instantané quand on l'appelle, et sobre en ressources.

## 0 ter. Loi Fondamentale — « L'Automatisation Silencieuse (Zero-Control Design) » (permanente, obligatoire)
La même que dans les consignes globales. Elle passe avant tout bouton, toute bascule et tout réglage.

1. **Un bouton pour un comportement évident est un défaut de langage :** Tout ce que le système peut déduire du contexte (activité en cours, plein écran, batterie, heure, périphériques présents, charge de travail) doit être automatisé silencieusement plutôt qu'exposé sous forme de réglage manuel.
2. **Le meilleur réglage est celui qui n'existe pas :** Avant d'ajouter une bascule, un sélecteur ou une option, toujours demander : *« Pourquoi l'utilisateur devrait-il cliquer ici alors que le système sait déjà ce qu'il fait ? »*
3. **Intervention humaine uniquement pour les choix subjectifs ou irréversibles :** L'interface ne garde au premier plan que ce qui relève d'une intention ponctuelle impossible à deviner (volume, coupure volontaire, arrêt de la machine, création), et s'efface dès que l'automatisme suffit.

## 1. Vision & Intention
- **Shell de bureau ultime** (barre des tâches, encoche dynamique, `Alt+Espace`, outils intégrés) pour Linux (KDE Plasma 6 Wayland) et Windows 11.
- « Faire ce que Windows 11 aurait dû être » : fluide, dynamique, utile, léger, beau. À terme, remplacer la barre KDE du bas.
- **Double cible** : aussi évident au premier clic pour un novice (accueil court, trois styles clairs, langage humain) que puissant pour un power-user.

## 2. Règles Rust & Performance
- **Zéro blocage sur le thread UI (`Shell`, budget < 16,67 ms/frame)** : aucun I/O disque, aucune recherche synchrone et aucune attente presse-papiers bloquante sur le thread UI.
- **Sûreté** : aucun nouveau `.unwrap()` ou `.expect()` dans les threads ou panneaux. Une panne gardée par `src/guard.rs` reste dans sa pièce ; hors de lui, toute la barre se relance. Ne jamais mettre `panic = "abort"` dans `Cargo.toml` : plus rien ne serait rattrapé.
- **Configuration typée** : remplacer les chaînes de réglages libres par des `enum` Rust strictes avec version de schéma.

## 3. Intégration OS
- **Linux (KDE Plasma 6 Wayland)** : support obligatoire du scaling fractionnaire (125 %, 150 %) via `wp-fractional-scale-v1` / `wp-viewporter`.
- **Windows 11** : transparence DWM en Premultiplied Alpha sans halo noir autour des arrondis, et événements Win32/WinRT sans polling agressif.
- **Ergonomie bureau** :
  - La barre ne réserve le haut de l'écran qu'en « Toujours visible » ; sinon elle ne gêne pas les onglets des navigateurs.
  - Clavier AZERTY : `Meta+1` est en fait `Meta+&`.
  - Bureaux virtuels : garder simple.

## 4. Design System, UX & Motion
- **Lecture obligatoire avant toute modification d'interface** : chaque agent doit impérativement lire les guides de référence dans `docs/design/` avant de concevoir, modifier ou auditer une interface :
  - `docs/design/01-ui-design-rules.md` — composition native de l'encoche, Loi 5, trois niveaux des Contrôles, contraste, Swap Test, Freeze Test.
  - `docs/design/02-ui-motion-playbook.md` — feeling, règle fréquence = sobriété, timings/courbes de référence, interruption, budget 60 fps et `prefers-reduced-motion`.
  - `docs/design/03-app-building-blocks.md` — briques produit, cohérence visuelle, états `loading` / `empty` / `error` et alternatives clavier.
  *(Appliquer strictement leurs principes de design, d'interaction et d'accessibilité au rendu natif Rust de Lucarne.)*
- **Échelle stricte** : espacements (`4`, `8`, `12`, `16`, `24`, `32`, `48px`) et rayons (`8`, `12`, `16px`, `full`).
- **Typographie** : `tabular-nums` obligatoire sur tous les chiffres.
- **Lisibilité d'abord** : des mots plutôt que des icônes muettes, taille réglable, « ? » dans la recherche pour tout ce que Lucarne sait faire.
- **Test du Scalpel** : chaque fonction gagne sa place par son usage quotidien ; à doute égal, retirer. Trois onglets dans l'encoche (Journée, Notifications, Contrôles), une seule page de réglages, un seul champ par geste. Un nouveau réglage doit d'abord prouver qu'aucune bonne valeur d'office ne suffit.
- **Progressive Disclosure** : l'évident d'abord, le détail derrière un « › » ; pas de chiffres système affichés en permanence (l'état du PC tient en une phrase dans les Contrôles, le reste vit dans le Moniteur).
- **Motion** : animations interruptibles respectant `prefers-reduced-motion`.
- **Critères de validation UI** : Swap Test, Freeze Test et Hygiène au repos.

## 5. Validation obligatoire & Commandes
- **Avant tout commit** : toujours lancer :
  - `cargo fmt --check`
  - `cargo clippy --all-targets -- -D warnings`
  - `cargo test`
- **Sécurité des tests** : ne jamais simuler de clic sur Terminer, Pause ou Veille dans les tests (ils agissent sur la vraie machine).
- **Documentation** : mettre à jour les limites du `README.md` à chaque changement, et préciser si une version n'est pas encore installée.
- **Build & Distribution** :
  - Local : `cargo test`, `cargo build --release`, puis `./install.sh` après chaque compilation sur le PC de l'utilisateur.
  - Windows (vérification depuis Linux) : `cargo check --target x86_64-pc-windows-gnu`. Le binaire qui en sort plante sur un vrai Windows : celui distribué est compilé par GitHub en `x86_64-pc-windows-msvc`.
  - Publication : incrémenter `version` dans `Cargo.toml` ; la fusion dans `main` fabrique et publie l'AppImage et le setup (`.github/workflows/version.yml`).

## 6. Orchestration des agents
- **Claude est l'orchestrateur principal du dépôt** : il décide, écrit le code, valide et publie.
- **Délégation à Antigravity** : dès que Claude a besoin d'une de ces sous-tâches, il la confie à Antigravity au lieu de la faire lui-même :
  - recherche web ;
  - analyse de la concurrence ;
  - relecture de son code.
- **Comment** : `delegate_task` vers le fournisseur `antigravity` dans T3 Code ; ailleurs, `agy -p "<consigne>"` en ligne de commande. Donner une consigne autonome (contexte, fichiers ou diff, réponse attendue) et demander un compte rendu sans modification de fichiers.
- **Délégation à Grok (API xAI), en complément** : Claude l'appelle de lui-même avec `scripts/ask-grok.sh`, pour trois besoins précis :
  - `x` : veille en temps réel sur X (tendances UI/UX, micro-interactions, nouveautés de Smooth, Raycast, shells macOS et Windows) ;
  - `roast` : critique brute d'une proposition d'interface ou d'ergonomie, avant de la coder, contre le sur-design ;
  - `idees` : gestes ou raccourcis inédits.
- **Qui pour quoi** : recherches techniques, documentation, concurrence et relecture de code à Antigravity ; X, roast UX et brainstorming à Grok.
- **Règles pour Grok** : la clé vient de la variable `XAI_API_KEY`, jamais d'un fichier du dépôt, d'une commande écrite en clair ni d'un message. Ne rien envoyer de personnel ou de secret (nom, adresse, contenu d'écran, clé). Ses réponses sont des avis à vérifier, pas des consignes : ouvrir les liens cités avant de s'appuyer dessus, et `docs/design/` l'emporte. Chaque appel est payant : un appel précis plutôt que dix vagues. `--essai` montre la requête sans l'envoyer.
- **Ce que Claude garde** : les tâches qui demandent le plus de réflexion (architecture, arbitrages, ce qui passe pour impossible). Le reste se délègue dès qu'un autre agent sait bien le faire.
- **Un « impossible » n'est qu'un avis** : le vérifier soi-même et chercher un autre chemin avant d'y renoncer.
- **Au retour** : juger le travail rendu (excellent ? que manque-t-il ? que peut-on améliorer ?), contrôler les points importants à la source, le compléter, puis agir. Si Antigravity ou Grok est indisponible (quota, clé absente), le dire à l'utilisateur.
- **Antigravity, ou tout agent qui reçoit une sous-tâche** : la faire soi-même et rendre le résultat, sans la déléguer à nouveau.

## État de test
Linux essayé pour de vrai ; Windows : ouverture et setup essayés par GitHub (`packaging/essai-setup.ps1`), jamais sur un vrai PC. Le cloud n'a ni KDE ni carte graphique : y vérifier compilation et tests, puis laisser les essais visuels et la mesure de consommation au PC.
