# Composition de l'encoche Lucarne

Règles natives. Elles remplacent toute fiche web (React, shadcn, CSS, landing). Avant de toucher une surface, les appliquer au rendu Rust.

## Loi 5 — Automatisation silencieuse

1. Un bouton pour un comportement évident est un défaut de langage. Ce que le contexte permet de déduire (activité, plein écran, batterie, heure, périphériques, charge) s'automatise en silence.
2. Le meilleur réglage est celui qui n'existe pas. Avant une bascule, un sélecteur ou une option : pourquoi cliquer ici, alors que le système sait déjà ce qu'on fait ?
3. Le premier plan garde seulement l'intention ponctuelle impossible à deviner : volume, coupure volontaire, arrêt de la machine, création. Dès que l'automatisme suffit, l'interface s'efface.

## Six lois de composition

1. **Trois niveaux, pas une pile.** Les Contrôles tiennent en trois bandes : gestes fréquents, état unifié, actions système. Une nouvelle capacité entre dans une bande déjà là, ou derrière un « › ». Elle n'ajoute jamais une rangée.
2. **Premier regard fixe.** En haut : les bascules utiles, le son, et la luminosité seulement si l'écran a besoin d'une main. Le reste se replie.
3. **Pas de doublon de la barre.** Ce qui est déjà sur la barre (icônes d'arrière-plan, état) ne revient pas dans le panneau.
4. **Une phrase, pas des chiffres.** L'état du PC tient en une phrase, sans pourcentages. Le détail vit dans le Moniteur.
5. **Rien de mort au premier regard.** Une carte absente (téléphone hors de portée, action indisponible) n'occupe pas le panneau. Elle apparaît seulement quand elle sert.
6. **Le poids suit le geste.** Réglages, Verrouiller et Éteindre restent accessibles. Quitter Lucarne n'est pas un geste quotidien : il vit dans les Réglages et le clic droit de la barre. Éteindre ne se range pas à côté d'un geste anodin.

## Socle visuel

- Espacements : `4`, `8`, `12`, `16`, `24`, `32`, `48`. Entre deux niveaux, `16`. Dans un niveau, `8`.
- Rayons : `8` contrôles, `12` cartes, `16` panneau, `full` pastilles.
- Chiffres en `tabular-nums`, seulement là où un chiffre est l'information (heure, volume).
- Contraste WCAG 2.2 AA. Cibles d'au moins `32` px de haut dans l'encoche, `44` dès qu'un doigt peut viser.
- Un seul accent. Pas de dégradé décoratif, pas de badge sur chaque ligne, pas de cartes imbriquées.
- Mots plutôt qu'icônes muettes. Chaque « › » mène vraiment plus loin.

## Avant de livrer

1. **Swap test** : si le même empilement marcherait pour un autre produit, la hiérarchie est trop générique.
2. **Freeze test** : à l'ouverture, au milieu, et une fois posé, rien ne se chevauche ni ne laisse un vide bizarre.
3. **Hygiène au repos** : l'encoche repliée ne montre que ce qui se passe maintenant.
4. **Loi 5** : chaque bouton restant est une intention, pas un état que le PC connaît déjà.
