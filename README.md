# Lucarne

Une barre vivante, une recherche instantanée et six outils, dans un seul binaire Rust. Windows et Linux.

![Barre et pilule](docs/hub.png)

## Lancer

- **Linux** : `./install.sh`, puis `lucarne`. `./install.sh --remove` défait tout.
- **Windows** : double-clic sur `dist/lucarne.exe`. Rien à installer. Pour quitter : `lucarne.exe quit`.

| Raccourci | Windows | KDE |
|---|---|---|
| Recherche | Alt+Espace ou Win | Meta+Espace, ou Alt+Espace après `lucarne hotkey` |
| Changer de fenêtre | Alt+Tab | Meta+Tab s'il est libre, sinon `lucarne switch` |
| Presse-papiers | Win+V | Meta+V s'il est libre |
| Application 1 à 9 | Win+1 à 9 (Windows) | Meta+1 à 9 s'il est libre, sinon Meta+Alt+1 à 9 |
| Résultat 1 à 9 dans la recherche | Alt+1 à 9 | Alt+1 à 9 |

Sur un autre bureau, associe un raccourci à `lucarne search`.

## La recherche

Un seul champ. Tape un nom, ou demande ; `?` montre tout ce qu'elle comprend, et chaque exemple se place dans le champ.

| Tape | Effet |
|---|---|
| `18% de 240`, `10 km en miles` | calcul, conversion |
| `dans 45 jours`, `jours avant 14/07` | dates |
| `minuteur 10 min`, `focus 25`, `Gym ven 7h`, `todo Pain` | minuteur, rendez-vous, tâche |
| `g recette crêpes` | recherche web. Aussi `yt`, `w`, `maps`, `tr`, `gh`, `d`, `lbc`, `amz` |
| `lien mdn developer.mozilla.org` | crée un raccourci web ; avec `{q}` dans l'adresse, il cherche |
| `texte adr 12 rue des Lilas` | garde un texte, que `adr` recopie. Sans texte, garde la dernière copie. `{date}`, `{jour}`, `{heure}`, `{copie}` se remplissent seuls |
| `:coeur`, `:fleche`, `:e aigu maj` | émojis, symboles et majuscules accentuées ; les plus utilisés passent devant |
| `volume 40`, `luminosité 60` | réglages directs |
| `> htop` | commande dans un terminal (Linux) |

**Ctrl+K**, ou clic droit sur un résultat : ses actions. Copier le chemin, terminal ici, réserve, corbeille, fermer les
fenêtres d'une application, favori, alias. Un **favori** s'affiche dès l'ouverture ; un **alias** (« ff » pour Firefox)
passe toujours en premier. **Tab** sur Fichiers, Images ou Documents montre un aperçu à côté de la liste. Ce que tu as copié se
retrouve aussi ici ; Ctrl+K, ou Ctrl+Entrée dans le presse-papiers, le garde sous un nom. La recherche retient aussi ce que tu choisis pour chaque début de frappe, et le remonte.

## Le guide

Le « ? » de la barre, ou Meta+Espace (Meta+Alt+Espace s'il est pris) : une lettre par fonction. Les mêmes lettres
marchent directement avec Meta+Ctrl : S le son, M la musique, F les fichiers, X coupe l'application active…
Il s'ouvre seul au tout premier lancement.

**Son** : une ligne par application, flèches pour choisir et régler, M pour couper.
**Musique** : lecture et paroles synchronisées. **Taille** de toute l'interface : réglages, Apparence.

## Le centre

Des compartiments séparés par un filet : date et heure, musique, minuteur, prochain rendez-vous. Un clic ouvre le
compartiment, le survol déplie le panneau à l'onglet correspondant : Journée, Musique, Outils, Système, Notifications.
Une seule échelle de tailles pour toute l'interface, vérifiée par un test (`echelle_unique`).

**Système** : processeur, mémoire, disque, réseau, et ce qui travaille le plus. En « Encoche + barre », ces chiffres
quittent la barre du bas et ne vivent plus que là ; l'encoche ne les signale que si un problème dure. Réglage
« Infos système » : Encoche ou Barre, pour toutes les dispositions.

## Bureaux virtuels

Un bureau par activité, sans rien fermer. **Meta+Ctrl+Q** (Place nette) ouvre un bureau vide et allume les bureaux
automatiques (KDE) : un vide attend toujours à droite, ceux qu'on vide disparaissent. Meta+Ctrl+← → pour passer de
l'un à l'autre, Maj en plus pour emporter la fenêtre. Les points de la barre disent ce que chaque bureau contient.
Coupé dans les réglages : le nombre de bureaux d'avant revient, aucune fenêtre n'est fermée.
Sous Windows, Meta+Ctrl+Q envoie seulement Win+Ctrl+D.

## Menus et gestes

- Clic droit sur une icône : fenêtres, ranger à gauche / à droite / agrandir / garder devant (KDE), son, actions propres à
  l'application, derniers fichiers (historique partagé du bureau, lu sur place).
- Fichier déposé sur une icône : l'ouvrir avec. Tenu dessus : sa fenêtre vient devant. Déposé au centre : la réserve.
- Molette sur une icône : son volume, ou la fenêtre suivante si elle ne joue rien.
- Musique : clic ou glissement sur la barre de lecture, clic sur une ligne des paroles pour y aller.
- Panneau central : molette sur les onglets, clic sur un jour, molette sur le minuteur (une minute par cran).
- Meta+Ctrl+Y rester éveillé, Z silence, G pipette, H garder devant, U vue globale, K focus de 25 minutes. Pipette, « garder devant » et vue globale : KDE seulement.
  Éveillé et Silence prennent fin si Lucarne s'arrête.

## Trois dispositions

Lucarne propose le choix une fois, puis Meta+Ctrl+J ou les réglages en changent à chaud :

- **Tout en haut** : applications, pilule et état sur une ligne. La barre du système reste en bas.
- **Encoche + barre** : la pilule seule en haut ; en bas, une vraie barre des tâches (icônes au centre ou à gauche,
  fine ou confort). Chaque bord a sa propre présence : Auto, Cachée ou Fixe.
- **Tout en bas**.

Fond en îlots séparés, ou en barre pleine d'un bord à l'autre. Choisir une disposition qui utilise le bas range la
barre du système ; revenir en haut la remet. **Meta+Ctrl+B** cache tout, jusqu'au prochain Meta+Ctrl+B ; le bord
rappelle alors les barres un instant.

## Barre et réglages

L'engrenage à droite de la barre ouvre les réglages (aussi : clic droit sur la pilule, ou `lucarne settings`).
Trois comportements devant une application :

- **Auto** (par défaut) : visible sur le bureau (Meta+D ou clic sur le fond d'écran compris), elle s'efface dès qu'une fenêtre la touche et revient par-dessus quand le curseur va au bord.
- Devant un navigateur, dont les onglets touchent le bord, seul le milieu du bord appelle la barre, en poussant
  environ une demi-seconde. Aucun clic n'est pris aux onglets. Les alertes s'affichent plus bas. Réglage : « Pousser contre le bord ».
- **Cachée** : seulement au bord de l'écran.
- **Fixe** : toujours visible, les fenêtres s'arrêtent dessous.

### Matière

Réglages, Apparence : **Unie**, ou **Verre liquide** (fond flouté par KWin, bord épais, reflet qui suit la souris),
avec sa densité. Sans flou disponible, le verre devient presque opaque pour rester lisible.
Le verre ne déforme pas l'image derrière lui : Wayland n'y donne pas accès.

### Remplacer la barre de KDE

Réglages, « Remplacer la barre de KDE » : elle se range hors de l'écran et
Lucarne reprend Meta et Meta+1 à 9. L'état d'origine est noté dans `~/.local/share/lucarne/barre-kde.json` avant tout
changement ; il est remis quand on coupe le réglage, avec `lucarne quit`, ou au lancement suivant après un arrêt brutal.
Si Lucarne ne démarre plus : `lucarne kde`.

### La pilule

Encoche soudée au bord, ou pilule flottante. Elle montre la musique aux couleurs de la pochette, le volume, la
luminosité, le micro, la charge, les notifications, les minuteurs. Molette : volume. Glissement latéral : titre
suivant ou précédent. Clic du milieu : pause. Clic : la musique et ses paroles. Survol : le panneau complet.

### Sur les icônes

| Geste | Effet |
|---|---|
| Survol | miniatures des fenêtres, à cliquer ou à fermer (KDE) |
| Clic | ouvre, passe à la fenêtre suivante, ou réduit celle qui est devant |
| Molette | volume de cette application seulement |
| Ctrl + clic du milieu | coupe le son de l'application |
| Clic du milieu | ferme la fenêtre (ou en rouvre une, au choix) |
| Clic droit | fenêtres ouvertes, volume, épingler, tout fermer |
| Glisser | range les icônes épinglées |

« Titres des fenêtres » dans les réglages donne un bouton par fenêtre, jamais regroupé.
Le clic sur le haut-parleur ouvre le son par application et, sous Linux, le choix de la sortie audio.

## Outils

`lucarne files | tasks | notes | calc | photos | settings`

**Fichiers** : onglets retrouvés à la réouverture, deux volets (Ctrl+D, F6 pour passer de l'un à l'autre),
aperçu (Espace), taille des dossiers, glisser-déposer entre dossiers, volets, onglets et lieux (Ctrl pour copier),
renommage en lot (F2), ZIP, copies avec progression et arrêt, Ctrl+Z pour revenir en arrière.
N'écrase jamais rien et supprime toujours vers la corbeille.

**Moniteur** : survole une courbe pour voir qui l'a causée, sur dix minutes. Tape `:8080` pour savoir qui tient un port,
ou un chemin complet pour savoir qui tient un fichier. Vue par programme, en arbre ou un par un ; mise en pause
d'un programme ; liste de ce qui se lance au démarrage.

**Notes** : brouillons gardés tout seuls. Deux fenêtres ouvertes en même temps réunissent leurs onglets au lieu de
s'écraser ; si le même onglet est modifié des deux côtés, la dernière version enregistrée l'emporte. Une session
illisible est gardée à côté, en `notes.json.bak`.

## Vie privée

Aucune connexion par défaut. La météo (Open-Meteo) et les paroles (LRCLIB) s'activent dans les réglages.
L'historique du presse-papiers reste en mémoire vive.
Une recherche web ouvre ton navigateur, rien ne part avant Entrée. Favoris, alias, textes gardés et choix appris restent
dans `~/.local/share/lucarne/store.json` (en clair : n'y garde pas de mot de passe) ; « Oublier les choix appris » efface l'apprentissage.

## Limites connues

- Windows : essayé sous Wine seulement, jamais sur un vrai Windows. La transparence autour des îlots, les médias,
  le Wi-Fi, le Bluetooth et le masquage de la barre des tâches y restent à vérifier.
- Windows : pas de notifications ni de codes dans la pilule, pas de réglage de luminosité, pas d'icônes de la zone de notification.
- Linux : la liste des fenêtres demande KDE. Sans layer-shell (GNOME), la barre devient une simple fenêtre.
- Devant une application en plein écran, le curseur au bord ne fait pas venir la barre ; le raccourci de recherche, si.
- Recherche : les textes gardés se copient, à toi de coller ; pas de remplacement automatique dans les autres applications.
  Pas d'extensions. Les émojis se dessinent avec la police du système (Noto Color Emoji ou Segoe UI Emoji) ; sans elle, seul
  leur nom s'affiche. Pas d'aperçu des PDF ni des documents de bureautique. Le nouvel Alt+Espace n'a été vérifié que par des tests et des captures, pas encore installé sur le PC.
- Fichiers : on peut déposer depuis une autre application, mais pas encore glisser vers elle.
- Moniteur : l'historique ne court que fenêtre ouverte. Graphique par programme : AMD et Intel sous Linux, toutes cartes sous Windows ; pas de température sous Windows. Les processus d'autres comptes restent invisibles à la recherche de port ou de fichier.
- Barre en haut ou en bas, pas sur les côtés. En « Encoche + barre », seule la barre du bas réserve sa place ; l'encoche fixe se pose par-dessus les fenêtres.
- Windows, « Encoche + barre » : la fenêtre de Lucarne couvre tout l'écran, découpée au contour des îlots.
- Les barres de musique de la pilule sont une animation, pas une mesure du son.
- Miniatures, icônes de notification, pastilles et bureaux virtuels : KDE seulement.
- Pas encore essayé sur un vrai KDE : l'aperçu d'application qui s'efface en entier, Meta+Tab validé en relâchant Meta,
  la hauteur juste avec deux écrans de tailles différentes. Vérifié en revanche dans un compositeur Wayland sans écran (Sway).
- Champ « Ajouter… » du centre : vide, il rend le clavier trois secondes après le départ de la souris ; avec un texte commencé, il le garde jusqu'à Entrée ou Échap.
- Une seule barre, sur un seul écran. Pas de synchronisation Google ou Outlook.

## Compiler

    cargo build --release
    cargo build --release --target x86_64-pc-windows-gnu

Polices : Inter (OFL) et Phosphor (MIT). Noms des émojis : Emojibase (MIT), licences dans `assets/`.
