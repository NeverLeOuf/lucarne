# Lucarne

Une barre vivante, une recherche instantanée et six outils, dans un seul binaire Rust. Windows et Linux.

![Barre et pilule](docs/hub.png)

## Installer

Tout est sur la page des [versions](https://github.com/NeverLeOuf/lucarne/releases/latest), rien à compiler.

- **CachyOS** : dans CachyOS Package Installer, active AppImage dans les réglages, puis « From GitHub… » et colle
  `https://github.com/NeverLeOuf/lucarne`. Il cherche ensuite les mises à jour tout seul.
- **Autres Linux** : `Lucarne-x86_64.AppImage`. Ouvre-la avec [Gear Lever](https://flathub.org/apps/it.mijorus.gearlever), qui la range
  dans le menu et trouve seul les versions suivantes. Avec [AM](https://github.com/ivan-hc/AM), l'adresse du dépôt suffit :
  `am -e https://github.com/NeverLeOuf/lucarne lucarne`, puis `am -u`. Après une mise à jour, relance Lucarne : la nouvelle
  prend la place de l'ancienne.
- **Windows** : `Lucarne-Setup.exe`, sans droits d'administrateur. Lucarne demande ensuite à GitHub, une fois par jour, s'il y a
  mieux ; Réglages, Version, « Installer ». Le setup n'est pas signé : si Windows s'en inquiète, « Informations complémentaires »,
  puis « Exécuter quand même ».

Pour retirer Lucarne sous Linux : `./Lucarne-x86_64.AppImage remove` (ou `lucarne remove` avec AM), puis supprime l'AppImage. Sous Windows, depuis les
applications installées. Notes et réglages restent.

Au lancement, l'AppImage pose une copie dans `~/.local/share/lucarne/app` : KWin n'accorde les miniatures et les menus qu'à un
programme qui ne change pas de place.

Avec les sources : `./install.sh`, puis `lucarne`. `./install.sh --remove` défait tout ; à faire avant de passer à l'AppImage.

| Raccourci | Windows | KDE |
|---|---|---|
| Lanceur d'applications | Win | Meta, avec « Remplacer la barre de KDE » |
| Recherche | Alt+Espace | Meta+Espace, ou Alt+Espace après `lucarne hotkey` |
| Changer de fenêtre | Alt+Tab | Meta+Tab s'il est libre, sinon `lucarne switch` |
| Presse-papiers | Win+V | Meta+V s'il est libre |
| Application 1 à 9 | Win+1 à 9 (Windows) | Meta+1 à 9 s'il est libre, sinon Meta+Alt+1 à 9 |
| Résultat 1 à 9 dans la recherche | Alt+1 à 9 | Alt+1 à 9 |

Sur un autre bureau, associe un raccourci à `lucarne search` et un à `lucarne launcher`.

## Premier lancement

Rien à régler : la barre arrive avec le style **Lucarne**, clair ou sombre comme ton système, et tes applications courantes déjà épinglées
(navigateur, fichiers, courrier, musique…, si elles sont installées). La barre du système se range, et revient quand Lucarne se ferme.

L'encoche entre en scène, puis s'ouvre sur une petite carte qui te salue (par ton prénom sous Linux, s'il est dans ton compte). Deux gestes, cochés dès
qu'ils sont faits :

- **Ta journée**, qui s'ouvre depuis l'encoche.
- **La recherche**, avec le raccourci qui marche sur ton PC, ou d'un clic.

La case « Ouvrir avec mon PC » est déjà cochée ; rien n'est changé au démarrage avant « Commencer », ni avec Échap.
« Choisir un autre style » mène aux réglages.

« Commencer » propose ensuite ce qui demande une information, en trois étapes facultatives (ce qui est déjà en place est sauté) :

1. **Météo et agenda** : ta ville, et ton agenda iCloud, Google ou un autre.
2. **Téléphone et codes** : relier ton téléphone, ajouter un premier code de connexion.
3. **Espace IA** : les agents trouvés sur ton PC, reliés à la barre d'un clic, ou une clé Claude ou Gemini.

À chaque étape : « Configurer », « Plus tard » (un seul rappel dans l'encoche, 24 h après, si ce n'est toujours pas fait) ou « Ne m'intéresse pas » (on n'en
reparle plus). « Configurer plus tard » passe tout le reste d'un coup.

Il ne prend ni le clavier ni les clics d'à côté : on peut continuer à travailler, il attend. « Revoir l'accueil » est dans les réglages.

Ensuite, des **astuces** : une ligne au pied de la recherche, de l'encoche, des contrôles et du presse-papiers, et un mot de l'encoche la première
fois que la barre s'efface. Faire le geste, ou la croix, la retire pour de bon ; sinon elle se tait après cinq fois. Réglages, Avancé, Données, « Astuces »
les coupe toutes.

## Le lanceur

La touche **Meta** (Win sous Windows) ouvre une grille : tes applications épinglées et favorites, puis les applications et fichiers qui viennent de servir.
La même touche la referme. « Toutes les applications » les range par ordre alphabétique. Sans la touche : clic droit sur la barre, « Toutes les applications ».

- **Tape** pour filtrer les applications et les fichiers récents, Entrée ouvre. « Chercher partout » passe la frappe à la recherche, qui sait aussi calculer
  et convertir : Alt+Espace reste sa porte directe.
- **Au clavier** : flèches d'une case à l'autre, Ctrl+Entrée pour épingler ou retirer, Échap pour reculer d'un pas.
- **Clic droit** : épingler, actions de l'application (nouvelle fenêtre…), montrer un fichier dans son dossier.
- **En bas** : Verrouiller, Veille, Redémarrer, Éteindre. KDE demande avant les deux derniers ; sous Windows, un second clic confirme.

Sous KDE, Meta appartient au menu de Plasma tant que « Remplacer la barre de KDE » est coupé ; elle lui revient dès qu'on le coupe.

## La recherche

À l'ouverture, avant toute frappe : ce qui te sert le plus, ce qui se passe en ce moment (minuteur, rendez-vous proche, lien
copié, musique) et les outils. Au-dessus, trois pilules disent quoi essayer (« Calcule = 245 * 19% ») et changent tour à tour ; un clic
place l'exemple dans le champ, sans rien lancer. Ce que tu n'as jamais essayé passe d'abord, la souris dessus les arrête. Pour les masquer : `?`, une ligne
« Essayer », Ctrl+K. `?` ou « Tout ce que je sais faire » ouvre le
catalogue complet, et `?son` le filtre. Un mot courant suffit souvent : « pomodoro » ou « traduire » mènent au bon outil.

| Tape | Effet |
|---|---|
| `= 245 * 19%`, `18% de 240`, `10 km en miles` | calcul, conversion |
| `50 € en USD`, `$20 en euros` | monnaies, au cours du jour de la Banque centrale européenne |
| `dans 45 jours`, `jours avant 14/07` | dates |
| `minuteur 10 min`, `focus 25`, `Gym ven 7h`, `todo Pain` | minuteur, rendez-vous, tâche |
| `g recette crêpes` | recherche web, ou `google recette crêpes`. Aussi `yt`, `w`, `maps`, `tr`, `gh`, `d`, `lbc`, `amz` |
| `lien mdn developer.mozilla.org` | crée un raccourci web ; avec `{q}` dans l'adresse, il cherche |
| `texte adr 12 rue des Lilas` | garde un texte, que `adr` recopie. Sans texte, garde la dernière copie. `{date}`, `{jour}`, `{heure}`, `{copie}` se remplissent seuls |
| `:coeur`, `:fleche`, `:e aigu maj` | émojis, symboles et majuscules accentuées ; les plus utilisés passent devant |
| `volume 40`, `luminosité 60` | réglages directs |
| `> htop` | commande dans un terminal (Linux) |
| `/`, `/densité`, `thème nord`, `animations calmes` | règle Lucarne |
| `/couleur` | prend une couleur à l'écran et la copie |

**`/` règle la barre sans la souris.** D'abord ce qui concerne l'application devant toi (l'épingler, couper son son, la ranger à gauche ou à
droite, la fermer), puis une trentaine de réglages avec leur valeur du moment. Entrée bascule un interrupteur ou ouvre les choix ; la barre
change sous tes yeux et la liste reste, pour enchaîner ou revenir. Sans `/`, un réglage se trouve aussi par son nom, comme une application.
Le reste (agendas, ville, dossiers fouillés, cycle jour et nuit) se règle toujours dans les réglages.

**Ctrl+K**, ou clic droit sur un résultat : ses actions. Copier le chemin, terminal ici, réserve, corbeille, fermer les
fenêtres d'une application, favori, alias. Un **favori** s'affiche dès l'ouverture ; un **alias** (« ff » pour Firefox)
passe toujours en premier. **Tab** sur Fichiers, Images ou Documents montre un aperçu à côté de la liste. Ce que tu as copié se
retrouve aussi ici, et Maj+Entrée la recopie en texte brut, sans mise en forme ; Ctrl+K, ou Ctrl+Entrée dans le presse-papiers, le garde sous un nom. La recherche retient aussi ce que tu choisis pour chaque début de frappe, et le remonte.

## Le guide

L'onglet Contrôles de l'encoche (ou le « ? », si tu l'ajoutes à la barre), ou Meta+Espace (Meta+Alt+Espace s'il est pris) : une lettre par fonction. Les mêmes lettres
marchent directement avec Meta+Ctrl : S le son, M la musique, F les fichiers, X coupe l'application active…
Cinq colonnes : Ouvrir, Suivre, Fenêtres, Sous la main, Barre et PC.

On y lit et on essaie dans la foulée. Survole une fonction, ou va dessus avec les flèches : ce qu'elle fait s'écrit en bas, avec
son raccourci direct. Clic, lettre, Entrée ou « Essayer » la lance. Ensuite :

- un panneau (son, musique, réglages…) porte un bouton « Guide » ; Échap ramène aussi au guide, sur la même fonction ;
- un interrupteur (éveil, silence, son de l'application, minuteur) agit sur place, sans fermer le guide ;
- une fenêtre, une capture ou le bureau prennent l'écran : l'encoche garde un bouton « Guide » trois minutes, même barre cachée
  (sauf après « Tout cacher », où Meta+Ctrl+B rend les barres).

Une coche marque ce qui a été essayé. Sur un petit écran, les gestes du bas laissent la place aux fonctions.

**Son** : une ligne par application, flèches pour choisir et régler, M pour couper.
**Musique** : lecture et paroles synchronisées. Les cinq barres suivent ce qu'on entend, des graves aux aigus, et la pochette éclaire l'encoche de
ses deux couleurs. Réglages, Données : « Barres de musique en rythme ». **Taille** de toute l'interface : réglages, Apparence.

## Le centre

Des compartiments séparés par un filet : date et heure, musique, minuteur, prochain rendez-vous. Un clic ouvre le
compartiment, le survol déplie le panneau à l'onglet correspondant : Journée, Musique, Outils, Système, Notifications,
Contrôles.
Une seule échelle de tailles pour toute l'interface, vérifiée par un test (`echelle_unique`).

Dès que la souris arrive, l'encoche s'étire et s'éclaire, puis s'ouvre.

**Journée** : en haut, une phrase dit la suite (« Libre jusqu'à 16:00 »), avec la météo à droite. S'il y a un rendez-vous ce jour-là, une fine ligne d'heures
le montre : la souris y lit chaque heure, un clic sur une heure à venir la retient, il reste à écrire quoi, puis Entrée (↑ et ↓ décalent d'un quart
d'heure). Un jour vide n'a pas de ligne, juste « Planifier ». Dessous, sept jours avec leur météo, les rendez-vous et les choses à faire.

**Un seul champ** : « Dentiste demain 16h-17h », « Acheter du pain », « minuteur 10 min ». Au bout du champ, une pastille dit ce qui a été compris (« demain, 16:00 – 17:00 »,
« À faire ») avant même d'appuyer sur Entrée ; la ligne ajoutée s'allume dans sa liste. Sans heure, c'est une chose à faire. Il comprend aussi « de 14h à 16h », « pendant 2h »,
« midi », « lundi prochain », « 12 janvier » et « dans 20 min ». Clique sur un rendez-vous pour le reprendre dans ce champ et changer son nom, son jour ou ses heures ; Échap renonce.
Une journée entière change de jour sans qu'on lui donne d'heure. « Réviser 2h » dure deux heures et reste une chose à faire ; pour un rendez-vous si tôt, écris « à 2h ».

**Annuler** : supprimer ou changer un rendez-vous, cocher une tâche, vider le presse-papiers, la réserve ou les notifications, refaire la barre dans Widget Studio… un message le dit au
bord du panneau ouvert, ou dans l'encoche, avec « Annuler » pendant sept secondes. Ctrl+Z fait pareil, sauf au milieu d'une phrase, où il corrige la frappe. Une suppression ou un changement ne part vers iCloud
ou Google qu'à la fin de ce délai ; un ajout part tout de suite, et y est repris si tu l'annules.

En bas du panneau, un minuteur se lance d'un clic (5, 10, 30 minutes ou 25 de concentration) ; quand de la musique est chargée, elle s'y
pilote aussi. Souris sur l'encoche, un clic : c'est parti.

**Micro, caméra et écran** (Linux) : l'encoche dit quelle application écoute, filme ou voit l'écran, tant que ça dure. Réglable.

**Discrète quand on partage l'écran** : dès qu'OBS, Discord, Meet, Zoom ou une autre application reçoit l'écran, les codes de connexion, les notifications, les messages
du téléphone, le QR du Wi-Fi et les notes se masquent tout seuls, et reviennent à la fin. « Montrer quand même » lève le masque pour ce partage ; si une autre application
se met à regarder, il retombe. Sous Windows, ces panneaux et la fenêtre Notes sont retirés de toutes les captures, partage ou non. Réglages, Barre, pour l'éteindre.

**Réseau** : « Connecter un téléphone à ce Wi-Fi » affiche un QR code à viser avec l'appareil photo, sans dicter la clé. Elle est lue à ce moment-là et oubliée quand
le panneau se ferme.

**Bluetooth** : si le service du système est arrêté (Linux), le panneau le dit et un bouton l'active ; KDE demande alors ton mot de passe.

**Système** : processeur, mémoire, disque, réseau, et ce qui travaille le plus. Sauf en « Deux barres », ces chiffres ne
vivent que là tant qu'on ne demande rien d'autre ; l'encoche ne les signale que si un problème dure. Réglage
« Infos système » : Encoche ou Barre, pour toutes les dispositions ; En haut ou En bas quand il y a deux bords. Ce choix reste
quand on change de disposition, s'il y garde un sens.
Sur une barre, une petite courbe (processeur) et des anneaux (mémoire, disque) les accompagnent s'il reste de la place.
Un clic sur une mesure ouvre le Moniteur à la bonne page : qui occupe le processeur, la mémoire, le disque ou le réseau. Déjà ouvert, il revient
devant. Le petit panneau reste là avec `lucarne monitor`.

**Contrôles** : Wi-Fi, Bluetooth, micro, nuit, éveil, silence, volume, luminosité, capture, verrouillage, réglages. Toujours
là, où que soient les boutons des barres. L'encoche fermée peut aussi montrer réseau et son (réglable).

## Bureaux virtuels

Un bureau par activité, sans rien fermer. **Meta+Ctrl+Q** (Place nette) ouvre un bureau vide et allume les bureaux
automatiques (KDE) : un vide attend toujours à droite, ceux qu'on vide disparaissent. Meta+Ctrl+← → pour passer de
l'un à l'autre, Maj en plus pour emporter la fenêtre. Les points de la barre disent ce que chaque bureau contient.
Clic droit sur ces points, ou « Bureaux virtuels » dans la recherche : aller sur un bureau, en ajouter, en supprimer (ses
fenêtres passent sur le voisin, rien n'est fermé), ou « Tout réunir ici » pour revenir à un seul bureau, ce qui coupe les bureaux
automatiques. Clic droit sur une application : « Bureau 1 2 3 » y envoie sa fenêtre.
Coupé dans les réglages : le nombre de bureaux d'avant revient, aucune fenêtre n'est fermée.
Sous Windows, Meta+Ctrl+Q envoie seulement Win+Ctrl+D.

## Menus et gestes

- Clic droit sur une icône : fenêtres, ranger à gauche / à droite / agrandir / garder devant (KDE), son, actions propres à
  l'application, derniers fichiers (historique partagé du bureau, lu sur place).
- Fichier déposé sur une icône : l'ouvrir avec. Tenu dessus : sa fenêtre vient devant. Déposé sur l'encoche : voir l'aimant, juste après.
- Molette sur une icône : son volume, ou la fenêtre suivante si elle ne joue rien.
- Un panneau ouvert depuis l'encoche porte un bouton « Encoche », en haut à gauche, qui y ramène ; Échap aussi. Les réglages
  s'ouvrent toujours au centre de l'écran.
- Musique : clic ou glissement sur la barre de lecture, clic sur une ligne des paroles pour y aller.
- Panneau central : molette sur les onglets, clic sur un jour, molette sur le minuteur (une minute par cran).
- Molette sur un curseur de son ou de luminosité : lui seul bouge. Dans les Réglages, elle fait défiler la page sans rien dérégler.
- Meta+Ctrl+Y rester éveillé, Z silence, G pipette, H garder devant, U vue globale, K focus de 25 minutes. Pipette, « garder devant » et vue globale : KDE seulement.
  Éveillé et Silence prennent fin si Lucarne s'arrête.

## L'aimant

Commence à glisser un fichier, une image ou du texte, où que ce soit : l'encoche s'ouvre et l'attend. Lâche ailleurs, elle se referme.
Une fois déposé, elle propose ce qui va avec :

![L'encoche après le dépôt d'une image](docs/aimant.png)

- **Image** : flouter une zone (un mail, une clé : la copie est illisible pour de bon, l'original reste), alléger (moins de 10 Mo, pour un message ou un site qui refuse les gros fichiers), passer en PNG ou en WebP, lire le texte qu'elle contient. La copie
  se range à côté de l'original, qui n'est jamais modifié.
- **Texte ou code** : résumer, traduire (en français, ou en anglais s'il l'est déjà), en faire une note.
- **Tout** : copier, ouvrir, montrer dans son dossier. Les fichiers restent dans la réserve ; « Actions », au survol d'une ligne, rouvre ce panneau.

Lire une image se fait sur le PC, sans rien installer. Résumer et traduire demandent une IA, à choisir dans Réglages, Données : Claude ou OpenAI avec ta clé, Ollama
sur ton PC, ou une autre adresse compatible. Sans choix, rien d'autre ne change.

Un onglet de navigateur qu'on détache n'ouvre pas l'aimant. Réglages, « L'encoche attire ce que tu glisses », le coupe : le dépôt sur l'encoche marche toujours.

**Vers l'extérieur** : une ligne de la réserve, ou un fichier reçu du téléphone, se tire hors de l'encoche vers une conversation, un dossier ou un montage. L'encoche reste
ouverte tant que la souris est dessus, puis s'efface pour montrer où lâcher.

## Le téléphone

Fichiers, photos, liens et messages passent entre le téléphone et le PC, sur le même Wi-Fi, sans câble ni compte. Éteint au départ : il s'allume dans Réglages, Données,
« Partage avec le téléphone », ou depuis le panneau « Téléphone » (Alt+Espace, « téléphone »). Tant qu'il est éteint, rien n'écoute sur le réseau.

- **Sur l'iPhone ou l'Android** : installe [LocalSend](https://localsend.org), gratuit. Sous Linux, KDE Connect marche aussi s'il est déjà associé.
- **Recevoir** : l'encoche descend et dit qui envoie quoi. Rien n'est écrit sans « Recevoir » ; deux minutes sans réponse valent un non. Les fichiers vont dans
  Téléchargements, sans jamais en remplacer un autre. Une photo s'affiche en grand : tire-la directement où tu veux, ou « Copier » puis colle. Un lien s'ouvre ou se copie d'un clic.
- **Envoyer** : glisse un fichier, les appareils à portée apparaissent sous la zone de dépôt, lâche-le sur l'un d'eux. Ou choisis un fichier de la réserve dans le panneau.
  Depuis Fichiers : clic droit, « Envoyer sur mon téléphone » (Ctrl+Maj+E), puis choisis l'appareil dans l'encoche. Rien ne part avant ce choix.
- Un transfert en cours se suit dans l'encoche, et s'en va avec lui.

## Quatre dispositions

Meta+Ctrl+J ou les réglages avancés en changent à chaud :

- **Tout en haut** : applications, pilule et état sur une ligne. La barre du système reste en bas.
- **Encoche + barre** : la pilule seule en haut ; en bas, une vraie barre des tâches (icônes au centre ou à gauche,
  fine ou confort). Chaque bord a sa propre présence : Auto, Cachée ou Toujours.
- **Deux barres** : en haut, les infos système à gauche, l'encoche au centre, réseau, son et notifications à droite ; en
  bas, seulement la recherche et les applications. Le haut et le bas ont chacun leur présence.
- **Tout en bas**.

Les réglages suivent la disposition : ce qui n'aurait aucun effet n'est pas proposé. Une option allumée mais sans place à l'écran
(titres, mesures, nom de l'application) est annoncée en tête des réglages, avec quoi faire. Sur une barre pleine, l'encoche fermée
se fond dans la barre.

Réglages, « Style de barre », pour ne rien régler soi-même. Chaque style est complet : disposition, densité, matière, animations, boutons.

- **Lucarne** (d'origine) : grandes icônes en bas, l'heure et ta journée dans l'encoche, qui s'écarte devant une fenêtre. Verre liquide, animations vives. Si tu avais l'ancien style d'origine (« Signature Smooth »), ta barre ne bouge pas.
- **Productivité Pro** : un bouton titré par fenêtre à gauche ; en haut, mesures du PC, puis fichiers, outils, raccourcis (« ? »), réseau, Bluetooth, son et batterie. Compacte, animations brèves.
- **Façon Mac** : nom et menus de l'application en haut à gauche, encoche au centre, boutons à droite, dock en bas.
- **Minimaliste** : presque rien, et tout s'écarte devant une fenêtre.

Chaque style apporte aussi sa règle de visibilité : des modules posés en haut y restent toujours visibles, un style épuré s'efface. Choisir de nouveau
le style en place remet la sienne.

Ce que tu changes ensuite est affaire de goût et te suit de l'un à l'autre : densité, boutons, titres, place des applications, fond, forme de l'encoche,
matière, animations. Les réglages disent lesquels (« Avec tes choix : densité, boutons ») et « Remettre d'origine » les oublie. Si le bord de l'écran
était coupé, choisir un style le rallume : sans lui, une barre qui s'efface ne reviendrait plus. Thème, taille, mesures suivies et applications épinglées ne bougent jamais. Une disposition composée
soi-même est gardée, « Ma barre » la reprend. **Économe** coupe flou, animations et miniatures, avec
n'importe lequel.

Réglages, Avancé, « Réseau, son et autres boutons » : les mettre dans l'encoche, en haut ou en bas, et choisir lesquels.
« L'essentiel » garde réseau, son, batterie et notifications ; le guide et les réglages restent dans l'onglet Contrôles et
au clic droit sur la pilule. Rangés dans l'encoche, ils laissent une barre réduite à la recherche et aux applications.

Fond en îlots séparés, ou en barre pleine d'un bord à l'autre. Choisir une disposition qui utilise le bas range la
barre du système ; revenir en haut la remet. **Meta+Ctrl+B** cache tout, jusqu'au prochain Meta+Ctrl+B ; le bord
rappelle alors les barres un instant.

## Google Agenda, iCloud et autres agendas

« Ajouter ton agenda » (dans la Journée ou le calendrier vides), Réglages, Avancé, Données, « Ajouter un agenda », ou `lucarne agenda` ouvrent un assistant dans l'encoche.
Il reste affiché à côté du site d'Apple ou de Google, et prend tout seul ce que tu y copies : rien à revenir coller.

| | Voir | Ajouter et supprimer |
|---|---|---|
| **Compte iCloud** | oui | oui, sur tous tes appareils |
| **Google Agenda** | oui, par un lien | dans Google, que Lucarne ouvre déjà rempli ou au bon jour (depuis Lucarne : voir « Google dans les deux sens ») |
| **Lien** (`webcal://`, `.ics` : Outlook, Nextcloud, école, club…) | oui | non |
| **Fichier `.ics`, ou `.zip` d'export** | une copie, sans mise à jour | non |

- **Relier iCloud** : écris l'adresse de ton compte, « Ouvrir la page d'Apple », puis « Connexion et sécurité », « Mots de passe pour applications » (pas « Mot de passe », qui est le vrai), **+**. Copie le mot de passe
  affiché : Lucarne se connecte, montre tes calendriers, et te laisse choisir où vont les nouveaux rendez-vous. Il faut la validation en deux étapes d'Apple. Ton vrai mot de passe
  n'est jamais demandé, et Lucarne refuse d'envoyer ce qui n'a pas la forme d'un mot de passe pour application.
- **Voir Google Agenda** : à gauche, passe la souris sur ton agenda, ⋮, « Paramètres et partage », et tout en bas copie l'« Adresse secrète au format iCal ». L'adresse de la page ou
  l'adresse publique sont reconnues, et Lucarne dit laquelle prendre.
- **Ajouter dans Google** : écris le rendez-vous dans Lucarne, puis « + Google » au bout de sa ligne. La page de Google s'ouvre avec le titre et l'heure ; il reste à
  enregistrer. Quand il revient par le lien, la copie de Lucarne s'efface d'elle-même ; d'ici là, rien n'est perdu.
- **Un fichier** : glisse-le sur l'encoche, « Ajouter à mes rendez-vous ». Sur l'assistant, les réglages ou le calendrier ouverts, il s'ajoute sans clic de plus. Un nouvel export du
  même agenda remplace l'ancien.

Écris « Dentiste 16h » dans la Journée ou le calendrier : le rendez-vous part dans l'agenda choisi, d'une heure par défaut. Sans connexion il reste marqué « En attente » et part plus
tard, même après un redémarrage. La corbeille, au bout de la ligne, supprime aussi là-bas, et s'annule ; pour une série, elle demande « Celui-ci » ou « Toute la série », et prévient
quand il y a des invités. Un clic sur la ligne la modifie, dans Lucarne comme dans l'agenda d'où elle vient. Un cadenas marque ce
qui se lit seulement : un clic dit pourquoi, et ouvre le site où le modifier.

Plusieurs agendas se fusionnent, chacun avec sa couleur et son nom ; chacun se masque ou se retire. « Déconnecter » oublie le mot de passe sans rien supprimer chez Apple. Les
rendez-vous apparaissent dans le calendrier, l'encoche et la pilule une demi-heure avant, même sans connexion. Sans agenda, rien ne tourne ; avec, une lecture tous les quarts d'heure,
sans travail si rien n'a changé.

### Google dans les deux sens

Deux chemins, aucun garanti tel quel :

- **Un mot de passe pour application**, dans l'assistant : « Google Agenda », puis « Essayer aussi de le modifier depuis Lucarne ». Google demande la validation en deux étapes. Il passe
  par une ancienne adresse que Google dit abandonnée, mais qui répond encore, à certains comptes selon des retours publics. Lucarne vérifie avant de dire que c'est relié ; en cas de
  refus, il le dit et propose le lien.
- **L'autorisation dans le navigateur**, la voie officielle. Il faut un identifiant d'application enregistré chez Google, que les versions publiées n'ont pas encore : l'assistant ne la
  propose donc pas. Pour l'activer dans ta propre compilation, dans la console Google Cloud : crée un projet, active « CalDAV API », crée un identifiant OAuth de type « Application de
  bureau », puis :

    LUCARNE_GOOGLE_ID=… LUCARNE_GOOGLE_SECRET=… ./install.sh

Pour les versions publiées, ce sont deux secrets du dépôt GitHub, aux mêmes noms. Tant que Google n'a pas vérifié l'application, il affiche un avertissement et se limite à cent comptes.

## Codes de connexion

Le coffre calcule les codes à 6 chiffres de la connexion en deux étapes, à la place du téléphone. **Alt+Espace**, « codes » (ou `lucarne codes`) l'ouvre.

- **Ajouter un compte** : sur le site, devant le QR code, choisis « Saisir la clé à la main » et colle-la avec le nom du site. Un lien `otpauth://` marche
  aussi et remplit tout seul. Le site demande ensuite un code : il est déjà affiché.
- **Importer tous ses comptes d'un coup** : « Importer depuis Google Authenticator / Authy ». Sur le téléphone : menu ≡, « Transférer des comptes »,
  « Exporter », puis montre le QR code à la webcam (Linux, avec ffmpeg), ou donne une capture. Les fichiers `.json` et `.txt` de 2FAS, Aegis, Bitwarden,
  Proton Pass et les listes de liens `otpauth://` marchent aussi, s'ils ne sont pas chiffrés. Les comptes déjà présents ne sont pas doublés.
- **Scanner un QR** : encadre le QR code affiché à l'écran, le compte s'ajoute tout seul. Sous Linux, il faut Spectacle ou grim. L'image est effacée aussitôt.
- **Codes par e-mail** : relie une boîte Gmail, iCloud ou autre avec un mot de passe d'application, gardé dans le trousseau. Lucarne lit les cinq
  derniers messages à l'ouverture du coffre, sans rien marquer comme lu. Outlook ne l'accepte plus depuis septembre 2024 : fais suivre ses messages vers une autre boîte.
- **Lien `otpauth://` copié** : l'encoche propose « Ajouter au coffre », un clic suffit ; le presse-papiers de Lucarne aussi (Ctrl+D). Ce lien n'entre jamais
  dans l'historique et Lucarne l'oublie après deux minutes. Il faut que l'historique du presse-papiers soit allumé : sinon Lucarne ne lit pas les copies.
- **À la connexion** : quand le titre de la fenêtre parle de connexion et nomme un de tes sites, l'encoche montre le code deux minutes au plus. Un clic
  le copie. Si deux comptes conviennent, elle propose de choisir. Rien d'autre du coffre ne reste affiché.
- **Codes reçus** par notification : même geste, trente secondes. Ils restent en mémoire vive.

Les clés vivent dans le trousseau du système (KWallet ou un autre sous Linux, Gestionnaire d'identification sous Windows), jamais dans un fichier de Lucarne.
Un code copié n'entre ni dans l'historique de Lucarne ni dans celui du système, et quitte le presse-papiers après une minute. Le serveur MCP n'a accès ni
aux clés ni aux codes. Au clavier : flèches, Entrée pour copier, Suppr pour retirer. Réglages, Données, « Codes de connexion » : s'allume au premier compte.

## Assistants IA (serveur MCP)

Claude Code, Antigravity ou un autre assistant de ton PC peuvent demander à Lucarne ce que tu as sous la main, ou lancer un minuteur.
**Coupé d'origine.** Réglages, Avancé, Données, « Assistants IA » :

1. Allume « Ouvrir Lucarne aux assistants » et coche ce qu'ils peuvent demander.
2. Dans le panneau IA, un clic sur « Claude Code » ou « Antigravity » les relie (l'original de leur fichier est gardé à côté). Dans les Réglages : « Copier la commande », puis colle-la dans un terminal, une seule fois. Pour un autre assistant, « Copier le bloc » donne le JSON de son fichier de
   serveurs MCP (Antigravity : `~/.gemini/config/mcp_config.json`).

| Case | Outils | D'origine |
|---|---|---|
| Rendez-vous | `prochain_rendez_vous` : titre, début, fin, dix au plus | cochée |
| Noms des fichiers | `chercher_fichiers` : des chemins, jamais le contenu | cochée |
| Minuteur et focus | `minuteur`, `focus` ; un minuteur en cours n'est pas remplacé sans le demander | cochée |
| Dernière copie | `presse_papiers` : la dernière seulement, jamais l'historique | décochée |
| Notes | `notes` : les brouillons, pas les fichiers ouverts à côté | décochée |

- **Tu le vois.** À chaque lecture, l'encoche le dit six secondes (« Claude Code lit ton agenda »). Pour une copie ou des notes, elle surgit même cachée,
  sauf si « Surgit pour une alerte » est coupé ou après « Tout cacher ». Les réglages listent les cinq dernières demandes.
- **Pas de barre, pas de lecture.** `lucarne mcp`, que l'assistant lance lui-même, ne lit rien seul : il demande à la barre, qui vérifie tes réglages à chaque fois.
- **Mots de passe.** Ce qui ressemble à un mot de passe, une clé ou un code de connexion est retenu ou masqué. Ce sont des indices, pas une garantie : un mot
  de passe fait de mots ordinaires passe. Ce que marque un gestionnaire de mots de passe n'entre jamais dans Lucarne.
- Lucarne n'envoie rien sur internet, mais un assistant transmet d'ordinaire ce qu'il lit à son propre service.

## Barre et réglages

Deux niveaux. **L'essentiel**, d'abord : style de barre, clair ou sombre, taille, lancement au démarrage, en images. L'interrupteur **Avancé**, en haut,
montre tout le reste en quatre pages. Qui mettait déjà Lucarne à jour depuis une version d'avant la 0.7 garde la vue complète et sa barre telle quelle.

Clic droit sur la pilule, onglet Contrôles ou `lucarne settings` : les réglages. L'engrenage peut revenir dans la barre.
Trois comportements devant une application :

- **Auto** (par défaut) : visible sur le bureau (Meta+D ou clic sur le fond d'écran compris), elle s'efface dès qu'une fenêtre la touche et revient par-dessus quand le curseur va au bord. Elle y reste tant que la souris n'en repart pas.
- Devant un navigateur, dont les onglets touchent le bord, seul le milieu du bord appelle la barre, en poussant
  environ une demi-seconde. Aucun clic n'est pris aux onglets. Les alertes s'affichent plus bas. Réglage : « Bord de l'écran ».
- **Cachée** : seulement au bord de l'écran.
- **Toujours** : toujours visible, en bas comme en haut ; les fenêtres s'arrêtent à son bord. Passer de l'un à l'autre redimensionne aussitôt les fenêtres agrandies.

Les réglages vivent dans `~/.config/lucarne/config.json` (`%APPDATA%\lucarne` sous Windows), modifiable à la main pendant que la barre
tourne. Une valeur que Lucarne ne comprend pas ne fait perdre que ce réglage-là. La barre et les outils peuvent y écrire en même temps :
chacun ne change que ce qu'il a touché. Quand une version change la forme du fichier, l'ancien reste à côté (`config.v1.json`). Réglages, Avancé, Données l'ouvre.

### Matière

Réglages, Avancé, Apparence, trois matières :

- **Liquide** (par défaut) : le fond d'écran passe à travers l'îlot comme sous une goutte, courbé et presque net sur les bords, flou et
  ravivé au milieu, là où l'on lit. Dès qu'une fenêtre est derrière un îlot, celui-ci passe en fondu au flou de KWin.
- **Dépolie** : le flou de KWin et une teinte égale.
- **Unie** : un fond plein, le plus léger.

« Transparence » règle les deux premières. C'est un souhait : la teinte s'épaissit d'elle-même jusqu'à ce que les mots se lisent sur ton fond
d'écran (contraste d'au moins 4,5 pour le texte, 3 pour les petits signes). Un test (`verre_lisible`) le vérifie pour chaque thème, en clair et en
sombre, du fond noir au fond blanc, à toutes les transparences.

Sur le verre, pas de cartes : le contenu y est posé directement, séparé par des filets, et une zone n'apparaît qu'au survol. Un fil de lumière
souligne ce qui est en cours : l'onglet ouvert, l'application active, la mesure choisie dans le moniteur.

Une seule échelle partout, tenue par un test (`rayons_espacements_mouvements`) : rayons de 8 (ce qu'on presse), 12 (ce qui regroupe), 16 (ce qui
s'ouvre) ou tout rond ; écarts entre éléments de 4, 8, 12, 16, 24, 32 ou 48. Tous les chiffres ont la même largeur : une heure ou une vitesse qui
change ne fait rien bouger autour.

### Thèmes

Réglages, Avancé, Apparence : douze thèmes, chacun en clair et en sombre, montrés tels quels. **Fond d'écran** (par défaut) tire ses couleurs
de ton image. **Graphite** et **Encre** sont sobres. **Catppuccin**, **Rosé Pine**, **Tokyo Night**, **Nord**, **Gruvbox**, **Everforest**,
**Kanagawa**, **Dracula** et **Ayu** viennent de palettes libres, ajustées pour que chaque mot reste lisible (crédits dans
`assets/PALETTES.md`). Le passage clair ou sombre garde le thème choisi, et un accent se choisit par-dessus.

La couleur vive va à ce qui agit : curseurs, interrupteurs, bouton principal, jour choisi. Une page ou un filtre choisi reste neutre, simplement
posé en relief ; sur les textes et les petits signes, la même couleur s'assombrit ou s'éclaircit pour rester lisible.

Les réglages avancés tiennent en quatre pages : Barre, Apparence, Comportement, Données. `lucarne settings apparence` ouvre la bonne.

### Jour et nuit (KDE)

Réglages, Avancé, Apparence, « Jour et nuit, sur tout le bureau » : chacun se met en automatique, ou reste sur ce que tu préfères.

- **Thème** : clair le jour, sombre la nuit (Plasma 6.5 et après), ou toujours l'un des deux. Un thème global que tu avais
  choisi garde sa moitié de la journée.
- **Couleurs chaudes** : le soir, toujours ou jamais, avec trois chaleurs. Le bouton « Nuit » des contrôles dit jusqu'à quand
  elles durent et les met en pause.
- **Fond d'écran** : Lucarne tire de ton image une version claire et une version sombre, et Plasma passe de l'une à l'autre
  en fondu. L'original n'est pas touché.

« Tout suivre le soleil » règle les trois d'un coup. C'est Plasma qui fait le travail, avec ses propres horaires : rien ne tourne
dans Lucarne, et tout se retrouve dans les réglages de KDE. « Remettre comme avant » rend le thème, les couleurs et le fond
d'origine, notés dans `~/.local/share/lucarne/jour-nuit.json` avant le premier changement.

### Police

Réglages, Avancé, Apparence, « Police », ou Alt+Espace puis `/police` : Inter, celle du système, Geist, Plus Jakarta Sans, IBM Plex Sans, et toutes celles
installées sur le PC. Chacune s'écrit avec ses propres lettres. La survoler, ou s'y arrêter aux flèches, habille toute la barre ; un clic ou Entrée la garde, partir
sans choisir rend la tienne. Quelle que soit la police, les chiffres gardent tous la même largeur et les lignes la même hauteur : rien ne saute.

### Sons

Les sons sont calculés en mémoire, sans fichier ni lecteur : un cran feutré de 12 ms sous les curseurs, muet quand de la musique joue, et des notes graves
pour les notifications, les codes et la fin du minuteur. Réglages, Avancé, Apparence, « Sons » : **Soie** (rond), **Tactile** (boisé) ou **Silencieux**, et leur volume.
La sortie audio s'ouvre au premier son et se referme une seconde et demie après le dernier.

### Animations

Rappelée par le bord, la barre sort depuis la souris : l'îlot le plus proche part d'abord et avec le plus d'élan. Un clic
éclaire la tuile depuis le point touché, un bouton s'enfonce sous le doigt, une application lancée fait bondir son icône. Réglages, Animations : **Vives**,
**Calmes** (sans rebond ni lumière, et les îlots ne se penchent plus) ou **Aucune**, et trois vitesses. Tant qu'on n'a rien choisi, Lucarne suit le système :
animations coupées dans KDE ou Windows, coupées ici aussi, jusqu'au moindre survol.

Trois règles pour tout ce qui bouge :

- **Une pièce reste, le reste change.** L'heure va de la pilule au coin du panneau en grandissant, sans jamais s'éteindre. Un clic dessus ouvre le calendrier.
- **Ce qui part laisse la place, sans vide.** L'ancien contenu sort en un dixième de seconde pendant que le nouveau arrive ; le pied du panneau suit le bord
  du verre ; la sélection glisse d'un choix à l'autre au lieu de s'éteindre ici pour s'allumer là. Dans l'encoche, une alerte attend que l'heure soit sortie.
- **Tout se détourne en route.** Ce sont des ressorts : changer d'avis au milieu repart de là où l'on est. Un bouton pressé rentre à 97 % en 0,1 s.

En bas, icônes et boutons répondent jusqu'au bord de l'écran : il suffit d'y lancer la souris. Pas en haut, où le bord
appartient aux onglets des navigateurs.

### Plusieurs écrans

Sous Linux, chaque écran a sa barre, qui s'efface selon ses propres fenêtres et suit les branchements à chaud. Un
raccourci s'ouvre sur l'écran où se trouve la souris si elle est sur une barre, sinon sur celui de la fenêtre active ; un seul
panneau est ouvert à la fois. Réglages, Comportement, « Une barre sur chaque écran » pour n'en garder qu'une.

### Menus des applications (KDE)

Réglages, « Menus des applications », coupé par défaut. Façon Mac : la barre porte le nom de l'application active, et un clic
ouvre ses menus, Fichier, Édition et la suite. Ils quittent alors les fenêtres. Une application qui n'en publie pas ouvre son
panneau habituel. Si KWin refuse de donner les menus, Lucarne le dit et ne retire rien aux fenêtres.

### Remplacer la barre de KDE

Réglages, « Remplacer la barre de KDE » : elle se range hors de l'écran et
Lucarne reprend Meta (le lanceur) et Meta+1 à 9. L'état d'origine est noté atomiquement dans `~/.local/share/lucarne/barre-kde.json` avant tout
changement ; il est remis immédiatement quand on coupe le réglage, avec `lucarne quit`, sur `SIGTERM`/`SIGINT`/`SIGQUIT` (même si l'affichage se fige), ou au lancement suivant après un arrêt brutal.
Fermer le terminal qui a lancé Lucarne (`SIGHUP`) la détache proprement sans fermer la barre.
Si Lucarne ne démarre plus : `lucarne kde` (qui débloque aussi tout panneau du bas resté réduit même si son identifiant Plasma a changé).

### Après une erreur

Une erreur reste là où elle arrive, et la barre continue :
- un panneau se referme et l'encoche le dit ; rouvert, il repart à neuf ;
- un îlot s'efface, puis revient au bout de quelques secondes. Trois erreurs de suite l'éteignent jusqu'au prochain lancement ;
- un outil (notes, fichiers…) garde ce qu'il peut et repart dans la même fenêtre ;
- la météo, les agendas, les mesures, l'index ou le son repartent seuls, avec une attente qui double à chaque échec.

Pour tout le reste, ou si KWin redémarre, Lucarne repart toute seule. Au-delà de trois reprises de suite, elle s'arrête et
rend la barre de KDE. La dernière erreur est notée dans `~/.local/share/lucarne/plantage.txt` (`%APPDATA%\lucarne`
sous Windows) : c'est le fichier à envoyer pour la faire corriger.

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

## Agents IA

L'encoche suit les agents qui travaillent sur le PC : Claude Code, Codex et Antigravity. Un point bat doucement pendant le travail ; elle s'ouvre quand un agent
t'attend ou a fini. Un clic mène droit à son terminal. Le PC ne se met pas en veille tant qu'un agent travaille (l'écran, si), et quinze minutes au plus quand il t'attend.

Pour les brancher : Réglages, Avancé, Données, « Agents IA ». Lucarne ajoute quelques lignes aux réglages de l'agent et les retire quand tu coupes ; une copie d'avant
reste à côté (`settings.json.avant-lucarne`). Les sessions déjà ouvertes sont à relancer.

**Quotas.** Ce qui reste de chaque période, l'heure où elle se renouvelle et, à ce rythme, celle où elle sera épuisée : dans le panneau (`Alt+Espace`, « Agents IA ») et le
module « Activité IA » du Widget Studio. L'encoche n'en montre les anneaux qu'à partir de 80 %, seulement pendant qu'un agent est actif et si ce module n'est pas déjà affiché.

**GitHub.** Ajoute un dépôt sur la même page : le panneau montre ses pull requests ouvertes et leurs builds, l'encoche annonce un build qui finit ou échoue.

Un autre outil peut se signaler lui-même :

```sh
lucarne agent start "Mon script" "compile"   # au travail
lucarne agent wait "Mon script" "ton avis ?" # t'attend
lucarne agent done "Mon script"              # a fini
lucarne agent end "Mon script"               # disparaît
lucarne agent link claude                    # brancher sans passer par les réglages (codex, agy) ; unlink retire tout
```

## Outils

`lucarne files | tasks | notes | calc | photos | settings`

**Fichiers** : onglets retrouvés à la réouverture, deux volets (Ctrl+D, F6 pour passer de l'un à l'autre),
aperçu (Espace), taille des dossiers, glisser-déposer entre dossiers, volets, onglets et lieux (Ctrl pour copier),
renommage en lot (F2), ZIP, copies avec progression et arrêt. Chaque opération dit ce qu'elle a fait, avec « Annuler » (ou Ctrl+Z). F1 montre tout ce qui existe.
- Copier, couper et coller marchent avec Dolphin et les autres applications. Une capture d'écran copiée se colle en fichier.
- Un nom est déjà pris ? Lucarne demande : garder les deux, remplacer (l'ancien part à la corbeille), fusionner deux dossiers ou ignorer.
- « Ouvrir avec… », favoris, duplication, propriétés et corbeille à parcourir, restaurer ou vider : au clic droit ou dans la barre latérale.
- Vers l'encoche : au survol d'un fichier ou au clic droit, « Mettre dans la réserve de l'encoche » (Ctrl+Maj+R) et « Envoyer sur mon téléphone »
  (Ctrl+Maj+E). Si le fichier fait partie d'une sélection, elle part en entier.
- Disques et clés USB à ouvrir et à éjecter (Linux, avec udisks2).
- À la place de Dolphin, si tu dis oui à la première ouverture ou dans Réglages, Données : tous les dossiers s'ouvrent dans Lucarne,
  « Afficher dans le dossier » des navigateurs compris. Couper le réglage rend sa place à l'explorateur d'avant.

Rien n'est écrasé. Une suppression va à la corbeille ; seul « Supprimer définitivement » ou « Vider », depuis la corbeille et après confirmation, ne s'annule pas.

**Moniteur** : de quoi se passer du moniteur du système.

- Une phrase dit ce qui ralentit le PC et à cause de qui (mémoire pleine, processeur à fond ou trop chaud, disque plein ou qui fait
  attendre, programme qui tourne sans arrêt), ou que tout va bien. « Montrer » mène au coupable.
- **Applications** : une ligne par vraie application, avec son nom et son icône. La flèche déplie ses processus. Un jeu Steam a sa propre ligne.
  Les programmes de fond disent à quoi ils servent ; ceux qui ne font rien tiennent sur une seule ligne. **Processus** montre tout,
  en liste ou en arbre.
- Clic sur Processeur, Mémoire, Graphique, Disque ou Réseau : grande courbe sur une ou dix minutes, chiffres, et qui s'en sert à l'instant survolé.
- Terminer demande à l'application de se fermer ; si elle ne répond pas, Lucarne propose de la forcer. Mettre en pause garde sa mémoire mais lui
  retire le processeur. Clic droit pour le reste. Au clavier : flèches, Entrée pour déplier, Suppr pour terminer.
- Tape `:8080` pour savoir qui tient un port, ou un chemin complet pour savoir qui tient un fichier.
- **Démarrage** : ce qui se lance avec la session, à couper ou à remettre.

Rien ne tourne quand il est fermé ; caché derrière d'autres fenêtres, il mesure cinq fois moins souvent. La mémoire que les processus d'une
application se partagent n'est comptée qu'une fois.

**Notes** : brouillons gardés tout seuls. Une copie devient une note depuis le presse-papiers (au survol, ou Ctrl+N). Deux fenêtres ouvertes en même temps réunissent leurs onglets au lieu de
s'écraser ; si le même onglet est modifié des deux côtés, la dernière version enregistrée l'emporte. Une session
illisible est gardée à côté, en `notes.json.bak`. Fermer une note pas enregistrée prévient, un second geste la jette, Ctrl+Maj+T la rouvre.

## Mémoire

Fichiers, Moniteur, Notes, Photos, Calculatrice et Réglages en fenêtre sont des programmes à part : fermés, ils ne prennent rien. La barre, elle, rend ce
qu'un panneau avait chargé une seconde et demie après sa fermeture : résultats, images, aperçus des fenêtres. Elle ne garde que ses propres icônes.
Après cinq minutes sans recherche, la liste des noms de fichiers retourne sur le disque ; la recherche suivante la relit.

Mesuré dans le cloud, sans carte graphique, avec 200 000 fichiers, après avoir ouvert puis fermé quinze panneaux (mémoire propre à la barre) :

| | 0.16.0 | 0.17.0 |
|---|---|---|
| Panneaux refermés, essai 1 | 96 Mo | 65 Mo |
| Panneaux refermés, essai 2 | 114 Mo | 64 Mo |
| Panneaux refermés, version finale | non refait | 63 Mo |

Une bonne part de ce qui reste (environ 35 Mo) est le dessin par le processeur, faute de carte graphique : sur un vrai PC, les chiffres seront différents.

Sur un vrai PC (KDE, 0.20.0), barre au repos : 56 Mo au lieu de 62 en 0.19.0, et 0,00 % de processeur mesuré sur la durée. Depuis la 0.21.0, préparer une image où rien n'a changé
ne demande plus aucune allocation (26 avant).

## Vie privée

Sous Linux, aucune connexion par défaut. Sous Windows, la version installée demande à GitHub une fois par jour s'il y a une mise à jour
(réglable), sans rien envoyer sur toi. La météo (Open-Meteo),
les paroles (LRCLIB) et les agendas en ligne s'activent dans les réglages. Convertir une monnaie télécharge la table des cours du jour
(Frankfurter, données de la Banque centrale européenne) : ni la somme ni les monnaies demandées ne partent, et rien n'est lu tant qu'on ne convertit pas.
Les mots de passe pour application (iCloud, Google) et l'autorisation de Google sont dans le trousseau du système (KWallet, GNOME Keyring, gestionnaire d'identification de Windows), et ne
partent que vers `icloud.com` ou Google. L'assistant ne regarde ce que tu copies que pendant qu'il attend un mot de passe ou un lien, vingt minutes au plus.
Les adresses d'agenda valent un mot de passe : elles restent dans `~/.config/lucarne/agendas.json`, lisible par toi seul comme la copie
des rendez-vous (`~/.local/share/lucarne/agendas-lus.json`). Lucarne ne parle qu'au serveur de l'agenda, toujours en https.
L'historique du presse-papiers reste en mémoire vive.
Les assistants IA n'ont accès à rien tant que tu ne l'as pas permis (voir « Assistants IA »).
Les vignettes des photos sont gardées dans `~/.cache/lucarne/vignettes` (100 Mo au plus) et partent avec `lucarne remove`.
La liste des noms de tes fichiers, sans leur contenu, est gardée dans `~/.cache/lucarne/index.bin` (`%LOCALAPPDATA%\lucarne` sous Windows), lisible par toi seul
sous Linux : la recherche est prête dès le lancement. Elle ne quitte pas le PC.
Les barres de musique écoutent le son qui sort du PC, jamais le micro, et seulement pendant que ça joue et qu'elles se voient. Rien n'est enregistré ni envoyé.
L'IA est coupée d'origine. Une fois choisie, un texte lui est envoyé seulement quand tu cliques sur Résumer ou Traduire, jamais une image ni le nom d'un fichier. Le service
choisi peut garder ce texte un temps (30 jours avec Claude Opus 5.6, le modèle proposé d'office) ; avec Ollama, il ne quitte pas le PC. La clé reste dans
`~/.config/lucarne/ia.json`, en clair mais lisible par toi seul sous Linux. Une image glissée depuis une page web peut être téléchargée depuis cette page.
Une recherche web ouvre ton navigateur, rien ne part avant Entrée. Favoris, alias, textes gardés et choix appris restent
dans `~/.local/share/lucarne/store.json` (en clair : n'y garde pas de mot de passe) ; « Oublier les choix appris » efface l'apprentissage.
Le lanceur y garde aussi les quarante dernières ouvertures faites depuis Lucarne, effacées par la même commande, et lit sur place la liste des fichiers récents du bureau.

Agents IA : tout reste sur le PC. Lucarne garde le nom de l'agent, son dossier, son état et ses quotas, jamais ce que vous vous écrivez. Elle ne modifie les réglages d'un
agent que si tu le branches. GitHub : rien ne part tant qu'aucun dépôt n'est ajouté ; ensuite Lucarne demande leur état à `api.github.com`, avec le compte de l'outil `gh`
ou un jeton gardé en clair dans `~/.config/lucarne/github.json`, lisible par toi seul sous Linux.

## Limites connues

- Agendas dans les deux sens (0.22.0) : ajout, suppression et retrait d'une fois dans une série essayés contre un vrai serveur d'agenda local (Radicale), pas encore confirmés avec
  un vrai compte. La connexion à un vrai compte iCloud marche ; aucun compte Google n'a été essayé en écriture. Google : le mot de passe pour application n'a été essayé avec aucun compte et peut être
  refusé, ou cesser de marcher un jour ; l'autorisation par le navigateur n'est pas activée dans les versions publiées ; seul l'agenda principal peut apparaître.
  Supprimer un rendez-vous où tu as invité du monde peut prévenir les invités.
- Champ unique, modification et annulation (0.23.0) : vérifiés par des tests, des rendus hors écran et un vrai serveur d'agenda local (Radicale), pas encore avec un compte iCloud ou
  Google. Un rendez-vous qui se répète ne se modifie pas d'ici : change-le dans l'agenda d'où il vient. Seule la dernière action s'annule. Passé les sept secondes, ce qui est
  effacé l'est vraiment. Modifié ailleurs au même moment, le rendez-vous
  garde ces autres changements ; son nom et ses heures sont ceux choisis dans Lucarne.
- Choisir un fichier, un dossier ou un nom d'enregistrement passe par la fenêtre du bureau (0.23.0) : jamais essayé sous Windows. « Relier » Claude Code ou Antigravity en un clic
  n'a été essayé que par un test sur le contenu du fichier.
- Import de fichiers (0.22.0) : essayé avec des exports fabriqués ; 40 agendas par archive, 32 Mo chacun. Un `.zip` protégé par un mot de passe est ignoré.
- Discrétion pendant un partage (0.21.0) : sous Linux, seuls les partages qui passent par PipeWire sont vus (tous ceux de Wayland : KDE, OBS, navigateurs, Discord). Une capture X11,
  une carte d'acquisition ou un téléphone qui filme l'écran ne le sont pas. Essayé avec un vrai PipeWire et un faux partage, pas encore avec une vraie réunion. Le masque arrive un
  instant après le début du partage. Sous Windows, il n'y a pas de détection : les panneaux privés sont exclus des captures, compilé seulement.
- Wi-Fi par QR code (0.21.0) : essayé avec un faux NetworkManager, jamais avec un vrai téléphone. Un réseau d'entreprise (avec un compte) ne se partage pas. Windows peut réserver la clé
  à un administrateur ; compilé seulement.
- Tirer un fichier hors de l'encoche (0.21.0) : essayé dans un vrai KWin sans écran, vers une application GTK. Une application X11 (par XWayland) n'a pas été essayée ; Windows
  compilé seulement.
- Bluetooth arrêté (0.21.0) : état et bouton vérifiés par captures ; l'activation, qui demande le mot de passe, n'a pas été essayée.
- Polices (0.20.0) : essayées par tests et captures sous Linux, y compris avec des polices du PC ; Windows compilé seulement. Une police sans certains signes les
  emprunte à Inter.
- Sons (0.20.0) : mesurés sur une vraie sortie PipeWire (sans clic au départ ni à la fin), pas encore jugés à l'oreille. Windows (WASAPI) : compilé, jamais entendu.
- Import des codes (0.20.0) : essayé avec des exports fabriqués, jamais avec un vrai téléphone. Authy n'a pas d'export : ses comptes se refont un par un. La webcam
  demande Linux et ffmpeg, et n'a été essayée qu'avec une image fixe. Un export chiffré est refusé avec le mode d'emploi, et le zip de Proton est à décompresser. Un QR code très
  dense photographié flou peut ne pas se lire : exporte moins de comptes à la fois.
- Agendas et téléphone guidés (0.20.0) : vérifiés par tests et captures, sans vrai compte ni vrai téléphone. Les SMS d'un iPhone n'arrivent pas : iOS ne les transmet à personne.
- Visibilité et place réservée (0.20.0) : les passages entre Toujours, Auto et Cachée sont mesurés dans un vrai KWin sans écran ; Windows compilé seulement.
- Lanceur (0.18.0) : vérifié par tests et rendus hors écran, pas encore installé ni essayé sur un vrai KDE ou un vrai Windows. L'échange de la touche Meta avec
  Plasma est essayé avec le vrai service de raccourcis de KDE (version 5) et un faux Plasma, sans presser la touche ; sous Windows, compilé seulement. Les applications récentes sont celles ouvertes depuis Lucarne. Les fichiers viennent de la liste partagée du bureau : une application qui n'y écrit pas n'y
  paraît pas. Redémarrer et Éteindre demandent Plasma sous Linux.
- AppImage : essayée dans un bureau Wayland sans écran (Sway), pas encore sur un vrai KDE ni avec CachyOS Package Installer, Gear Lever ou AM. PC 64 bits
  Intel ou AMD, glibc 2.35 au moins (Ubuntu 22.04, Debian 12, Fedora 36 et après).
- Setup Windows : pose, remplacement pendant que la barre tourne et retrait essayés chez GitHub, sur Windows Server 2025. Le bouton « Installer » des réglages n'a pas encore
  servi avec une vraie version suivante.
- Windows : la barre s'ouvre sur Windows Server 2025, transparence comprise, mais n'a jamais servi sur un vrai PC. Les médias,
  le Wi-Fi, le Bluetooth et le masquage de la barre des tâches y restent à vérifier. Il faut une carte graphique avec OpenGL :
  dans une machine virtuelle sans elle, la barre ne démarre pas.
- Windows : pas de réglage de luminosité, de pipette ni d'aperçu des fenêtres ; Windows ne laisse pas gérer ses bureaux virtuels, Win+Tab les montre.
- Windows, 0.4.3 : bord de l'écran, son, batterie, réseau, musique, presse-papiers et thème suivent les annonces de Windows, au lieu d'être relus
  sans cesse. Presse-papiers, bord et réglages essayés sur le Windows de GitHub ; son, batterie, radios et musique compilés seulement. Jamais essayé sur un vrai PC.
- Windows, notifications (0.4.3) : il faut l'accord de Windows, qui peut le refuser à un programme venu d'ailleurs que du Store ; l'encoche reste alors
  sans notifications. Jamais essayé sur un vrai PC.
- Windows, petites icônes des applications (0.4.3) : elles passent dans Lucarne quand « Masquer la barre des tâches » est allumé. Clics simples, clic droit et
  clic du milieu ; pas de molette. Essayé avec une fausse application, jamais sur un vrai PC.
- Windows, plusieurs écrans : Lucarne sait sur quel écran est chaque fenêtre, mais n'affiche encore qu'une barre, sur l'écran principal.
- Son sous Linux (0.4.3) : liaison directe avec PipeWire (par sa porte PulseAudio, `pipewire-pulse`) ou PulseAudio, sans `wpctl` ni `pactl`. Sans cette
  porte, pas de volume ni de son par application. Essayé avec un vrai PipeWire dans le cloud, pas encore installé ni sur ta carte son.
- Casque Bluetooth (0.10.1) : reconnu dès qu'il se connecte, le son y passe puis revient où il était quand il s'en va (réglage « Le son suit le casque
  Bluetooth »). Linux : essayé avec un faux BlueZ et un vrai PipeWire (`packaging/essai-casque.sh`), jamais avec un vrai casque, pas encore installé. Le niveau de
  batterie est celui que BlueZ annonce ; gauche, droite et boîtier séparés demandent un BlueZ récent et un appareil qui les donne. Windows : le changement de
  sortie passe par une porte que Microsoft ne documente pas ; si elle est refusée, les réglages de son de Windows s'ouvrent. Appels essayés sur le Windows de GitHub seulement,
  sans casque ; un casque Bluetooth LE Audio sans mode classique n'y est pas reconnu.
- Carte du casque (0.12.1) : elle descend de l'encoche à la connexion avec le nom, la batterie et un bouton pour rendre le son à la sortie d'avant, puis s'efface au bout
  de six secondes. Elle ne s'ouvre pas par-dessus un panneau ni sur les onglets d'un navigateur : l'encoche le dit alors en petit. Vérifiée par tests et rendus hors écran, pas
  encore installée ni vue avec un vrai casque. Un casque déjà connecté au lancement ne prend plus le son.
- Script KWin unique (0.4.3) : fenêtres, bord et bureaux essayés avec KWin 6.3 et 6.8.4 sans écran, pas encore installé. Si KWin l'arrête, il est rechargé en 25 secondes au plus,
  ou au premier clic qui en a besoin.
- Linux : la liste des fenêtres demande KDE. Sans layer-shell (GNOME), la barre devient une simple fenêtre X11
  posée en haut ou en bas, découpée au contour des îlots si le bureau n'a pas de transparence ; elle demande `libxkbcommon-x11`.
  Essayé avec KWin X11 et Openbox dans le cloud, jamais sur un vrai PC, et pas encore installé. Pas de bande réservée en mode
  fixe, et une seule barre. `lucarne` lancé dans un terminal dit « mode fenêtre » dans ce cas. Le `.exe` n'est pas fait pour Wine.
- L'accueil en une carte, sa configuration en trois étapes, la ligne d'heures de la Journée et le style Lucarne (0.19.0) : installés sur KDE, panneau Journée vu en
  vrai ; le parcours de configuration et son rappel du lendemain sont vérifiés par tests et captures, pas encore suivis de bout en bout à la main. Une clé
  OpenAI ou d'un autre service se règle dans Réglages, Données. Windows : compilé seulement ; l'accueil y salue sans prénom.
- Encoche vivante, bandeau supérieur continu, Smart Stack à la molette, Widget Studio et Temps d'écran par catégorie (0.17.0) : vérifiés par tests et contrôle des places sur toutes les largeurs, pas encore installés ni essayés sur un vrai écran KDE ou Windows. Le bandeau supérieur continu en verre dépoli intègre l'encoche et les widgets gauche/droite (masqué uniquement en plein écran ; en mode Auto, toucher n'importe quel point du bord haut révèle toute la rangée). Un coup de molette sur un widget fait défiler les cartes (Média, Perf, Météo, IA, Temps d'écran) façon Smart Stack sans élargir la barre ni voler de widget de l'autre côté. Les mini-panneaux Réseau, Bluetooth, Énergie, Espace IA (agents locaux cliquables en 1 clic, quotas en direct et sessions IA dans les navigateurs : Claude, Gemini, ChatGPT, Perplexity) et Temps d'écran (suivi local toujours actif à 0 % CPU au repos, oublié chaque nuit) s'ouvrent au clic sur leur icône ou module respectif.
- Lecteur média (scrubbing exact & badge LIVE), presse-papiers texte brut, calendrier et panneau Son (0.17.0) : vérifiés par tests unitaires et compilation Linux/Windows, pas encore installés ni éprouvés sur un vrai lecteur MPRIS/SMTC. Le scrubbing au clic et au glisser envoie la position absolue (`SetPosition` MPRIS avec repli `Seek` sous Linux, `TryChangePlaybackPositionAsync` SMTC sous Windows) avec aperçu du timecode sous le curseur ; tout flux sans durée ou > 24 h (YouTube Live, Twitch, radio) affiche un badge `● LIVE`.
- Capture express (floutage de zone sensible et OCR) & pipette couleur `/couleur` (0.17.0) : le floutage mosaïque irréversible et le formatage/parsing HEX/RGB/HSL sont vérifiés par tests unitaires ; la pipette native (`org.freedesktop.portal.Screenshot.PickColor` sous Wayland KDE, `GetPixel` GDI sous Windows) et la libération des caches à la fermeture n'ont pas encore tourné sur un vrai PC.
- Mémoire rendue et outils reliés (0.17.0) : essayés dans un bureau Wayland sans écran (Sway), pas encore installés ni mesurés sur un vrai KDE. Windows :
  compilé seulement. Pas essayés en vrai : l'envoi depuis Fichiers jusqu'à un téléphone, l'ajout d'un lien copié dans un vrai trousseau, et le retour au premier
  plan d'un Moniteur déjà ouvert. Fichiers a besoin que la barre tourne pour la réserve et le téléphone. Le presse-papiers du système garde le lien `otpauth://`
  tant qu'il n'est pas ajouté au coffre ; un autre historique, comme celui de KDE, peut l'avoir gardé.
- Résilience SIGHUP / SIGTERM / SIGQUIT et restauration KDE/Windows (0.16.0) : vérifiées par tests unitaires et compilation Linux/Windows, pas encore installées ni éprouvées lors d'une vraie déconnexion de session Plasma ou Windows.
- Coffre des codes (0.14.0 à 0.17.0) : pas encore installé. Essayé avec GNOME Keyring et un bureau Wayland sans écran, jamais avec KWallet ; sous Windows, compilé seulement.
  La page est reconnue à son titre : un site qui n'y écrit ni son nom ni « connexion » n'est pas vu, et un site trompeur peut imiter ce titre, donc regarde
  l'adresse avant de coller. Lecture des QR codes 2FA à l'écran (Spectacle/grim sous Linux, capture GDI sous Windows) et lecture des codes par e-mail (assistant Gmail/Outlook/iCloud/IMAP en lecture seule TLS, mot de passe d'application gardé dans le trousseau système) : vérifiées par tests unitaires, jamais essayées sur un vrai bureau ni une vraie boîte mail. Pas d'export ; garde les codes de secours donnés par chaque site. Un programme lancé sous ton
  compte peut lire un trousseau ouvert. Sous X11, un code copié peut entrer dans l'historique d'un autre gestionnaire de presse-papiers.
- Aimant et actions au dépôt (0.12.0) : pas encore installés ni essayés sur un vrai PC. Essayés avec de vrais glisser-déposer sous KWin 6.8.4 et 6.3 sans écran, depuis
  une application Wayland et une application X11. Sous Windows, essayés seulement sur le Windows de GitHub. L'ouverture dès le début du glisser demande KDE
  avec Xwayland, ou Windows ; ailleurs, l'encoche réagit quand on arrive dessus. Avec un KWin d'avant sa réécriture (6.3 par exemple), elle peut rester ouverte six
  secondes après un glisser abandonné.
- Partage avec le téléphone (0.14.0 à 0.17.0) : guide en 2 étapes avec QR code LocalSend / KDE Connect intégré, pas encore installé. Essayé dans le cloud avec le vrai programme LocalSend dans les deux sens, et avec un faux KDE Connect ;
  jamais avec un vrai téléphone, un vrai KDE ni un vrai Windows. Un appareil dont LocalSend a le chiffrement coupé n'est pas proposé. Si LocalSend tourne aussi sur ce PC,
  lance-le avant Lucarne : les deux veulent la même porte, et Lucarne sait en prendre une autre. Un pare-feu Linux (ufw ou firewalld) peut cacher le PC ; le panneau propose
  de l'ouvrir au réseau local. Sous Windows, c'est le pare-feu de Windows qui pose la question. KDE Connect range lui-même ce qu'il reçoit et ouvre lui-même les liens, sans
  demander à Lucarne, et n'envoie pas de dossiers.
  Chaque réception demande « Recevoir », même d'un appareil connu : LocalSend ne prouve pas qui envoie, accepter d'office laisserait n'importe qui du réseau déposer un fichier.
- Lire le texte d'une image : français et anglais sous Linux, langues installées dans Windows sous Windows. Fait pour des captures et des documents nets, pas pour
  l'écriture à la main. L'AppImage emporte le lecteur ; installé depuis les sources, il lui faut `tesseract` et ses données françaises.
- Résumer et traduire : essayés avec un faux service, jamais avec une vraie clé. Au-delà de 200 000 caractères, le texte est refusé.
- Assistants IA (0.11.0) : pas encore installé. Le protocole (versions de novembre 2024 à juillet 2026) et le témoin sont essayés par des tests, et l'aller-retour
  complet avec une vraie barre sous Linux, dans le cloud ; jamais avec Claude Code ou Antigravity eux-mêmes, ni sur un vrai KDE. Sous Windows, le tube entre l'assistant
  et la barre n'est essayé que par un test, chez GitHub. Le nom de l'assistant est celui qu'il se donne. `focus` lance la session de concentration actuelle (le compte à rebours),
  sans couper les notifications. Un secret déjà lu par l'assistant ne se reprend pas.
- Mouvements et échelles (0.9.0) : vérifiés image par image hors écran, avec des tests, pas encore installés ni vus sur un vrai écran. Le calcul d'une image prend
  au plus 10 ms dans le cloud, sans carte graphique ; le dessin par la carte reste à mesurer sur un vrai PC. Passer à la recherche, au presse-papiers ou aux
  fenêtres depuis un autre panneau change le contenu d'un coup : ils repartent de zéro. L'échelle des écarts porte sur les pages et les marges, pas sur chaque détail dessiné.
- Accueil à essayer, pilules de la recherche, encoche au survol et monnaies (0.8.0) : essayés par des tests, des captures et un premier lancement cliqué de bout en bout sur un bureau X11 virtuel, pas encore installés ni vus sur
  un vrai KDE, sous Windows ou par un débutant. Avec plusieurs écrans, le raccourci pressé pendant l'accueil peut ouvrir la recherche sur l'autre écran au lieu
  d'allumer les touches. Les cours sont ceux du dernier jour ouvré ; sans connexion, les derniers lus servent, avec leur date.
- Barre appelée au bord, retour à l'encoche, réglages au centre et arrêt attendu par `lucarne quit` : vérifiés avec KWin 6.8.4
  et 6.3 sans écran, pas encore sur un vrai PC.
- Erreur gardée dans sa pièce : pannes provoquées dans un panneau, un îlot et un service de la vraie barre, sous X11 sans écran ; pas encore
  installée. Une erreur dans le calcul des places, le clavier global, le presse-papiers ou les fenêtres passe toujours par la reprise complète.
- Reprise après une erreur : vérifiée sous Sway sans écran, pas encore installée. Elle ne couvre pas un arrêt forcé par le système
  (mémoire épuisée, pilote graphique en faute), ni la fenêtre X11 quand le bureau redémarre. Sous Windows, elle est compilée mais jamais essayée.
- Échelle 125 et 150 % (0.4.1) : la barre se dessine à la taille exacte de l'écran, donc nette. Vérifié avec KWin 6.3 et Sway sans écran, pas
  encore installé. Un bureau qui ne donne pas l'échelle exacte garde l'ancien rendu, un peu flou.
- Coller : si l'application qui a copié ne répond pas en 0,8 s, rien n'est collé. Sous Linux, le clic du milieu dans un outil n'a pas ce délai.
- Windows, 0.4.1 : la barre est prévenue des changements de fenêtre au lieu de les relire. Jamais essayé sur un vrai PC.
- Recherche de fichiers (0.4.2) : un fichier créé, renommé ou effacé s'y voit en deux secondes environ. Sous Linux, les 16 000 dossiers les plus hauts
  au plus sont suivis ainsi, moins si le système en accorde peu ; les autres sont revus à l'ouverture de la recherche. Sous Windows, les disques fixes
  seulement, et jamais essayé sur un vrai PC. Pas encore installé.
- Fluidité (0.4.1) : mesurée dans le cloud, sans carte graphique, avec 400 000 fichiers ; pas encore installée ni ressentie sur un vrai PC.
- Devant une application en plein écran, le curseur au bord ne fait pas venir la barre ; le raccourci de recherche, si.
- Recherche : les textes gardés se copient, à toi de coller ; pas de remplacement automatique dans les autres applications.
  Pas d'extensions. Les émojis se dessinent avec la police du système (Noto Color Emoji ou Segoe UI Emoji) ; sans elle, seul
  leur nom s'affiche. Pas d'aperçu des PDF ni des documents de bureautique. Le nouvel accueil et ses propositions : vérifiés par tests et captures, pas encore installés.
- Fichiers : on peut déposer depuis une autre application, mais pas encore glisser vers elle ; copier et coller, si. Pas d'adresses réseau
  (smb, sftp) ni de disques chiffrés à déverrouiller, pas de vignettes des vidéos ni des PDF. « Afficher dans le dossier » demande que la barre
  tourne, et que Dolphin soit fermé. Couper-coller avec les autres applications demande un bureau qui partage son presse-papiers (KDE, Sway).
  Windows : « Couper » vers l'Explorateur copie, pas d'éjection, et l'Explorateur reste celui par défaut.
- Nouveautés des Fichiers (presse-papiers partagé, noms déjà pris, corbeille, « Ouvrir avec », explorateur par défaut) : essayées par des tests
  et sous Sway sans écran, pas encore sur un vrai KDE ni installées. Ouvrir et éjecter une clé USB n'a jamais été essayé avec une vraie clé.
- Moniteur : l'historique ne court que fenêtre ouverte. Pas de réseau par application, pas de ventilateurs ni de services systemd. Pas de température
  ni de phrase sur l'attente du disque sous Windows. Les processus d'autres comptes ne se terminent pas et restent invisibles à la recherche de
  port ou de fichier. Une application lancée hors du bureau (script, terminal) compte pour ce terminal, ou apparaît sous le nom de son programme.
- Moniteur, carte graphique sous Linux : AMD par le noyau, NVIDIA par son pilote (essayé avec un faux pilote seulement), Intel par la somme de ce que tes
  programmes utilisent, sans mémoire ni température. Une carte endormie n'est pas réveillée.
- Le nouveau moniteur a été vérifié par tests, captures et une vraie fenêtre sous Sway sans écran, jamais sur un vrai KDE, et n'est pas encore installé.
- Barre en haut ou en bas, pas sur les côtés. En « Encoche + barre » et « Deux barres », seule la barre du bas réserve sa place ; ce qui est en haut se pose par-dessus les fenêtres.
- Windows, « Encoche + barre » et « Deux barres » : la fenêtre de Lucarne couvre tout l'écran, découpée au contour des îlots.
- Windows, halo noir autour des îlots (0.8.1) : la barre est composée par Windows lui-même, sans dépendre du pilote graphique. Le halo a été reproduit puis
  supprimé sur le Windows de GitHub, en retirant la transparence à la fenêtre comme le font certains pilotes ; jamais essayé sur les PC où il a été vu. Si Windows
  refuse cette composition, la barre se découpe au ras des îlots, sans ombre.
- Barres de musique en rythme et lueur de la pochette (0.10.0) : la mesure porte sur tout ce qui sort du PC, pas sur le lecteur seul ; une vidéo ou un appel
  pendant la musique les fait bouger aussi. Linux : essayé avec un vrai PipeWire sans carte son, changement de sortie compris, pas encore sur un vrai KDE ni installé.
  Windows : compilé et lancé sur le Windows de GitHub, jamais avec une vraie carte son. Un son en mode exclusif (WASAPI) n'y est pas mesurable. Sans mesure possible, les
  barres restent un dessin immobile.
- Agents IA (0.15.0) : pas encore installés, ni essayés sur un vrai KDE ou un vrai Windows. Claude Code : essayé avec la vraie application (2.1.358) reliée à un faux serveur. Codex, Antigravity
  et GitHub : écrits d'après leur documentation, vérifiés par tests seulement, comme le maintien d'éveil et l'onglet de Konsole.
- Agents IA : après ton accord, « t'attend » reste affiché jusqu'à la fin de l'outil, sauf si tu as regardé son terminal. Antigravity ne dit pas quand il attend. Codex demande d'accepter
  les lignes de Lucarne avec `/hooks`. Un agent dans tmux, SSH ou un conteneur est suivi au mieux, mais sa fenêtre peut rester introuvable. GitHub : seuls les builds
  d'Actions comptent, relus chaque minute au plus vite, bien moins souvent sans compte.
- Quotas IA : ceux de Claude Code et d'Antigravity passent par leur ligne d'état, à allumer à part, et ne bougent que pendant qu'ils servent.
- KDE compte toute écoute comme un micro : son icône « Microphone », au nom de Lucarne, peut s'allumer dans sa propre barre tant que les barres de musique se voient.
  Lucarne retire cette icône de sa zone de notification quand elle est seule en cause, et la montre dès qu'une autre application ouvre le micro.
- « Deux barres », les boutons au choix, l'onglet Contrôles, le verre, les nouvelles animations, le clic au bord et la musique
  dans la Journée : vérifiés par tests et rendus hors écran, pas encore installés ni essayés sur le PC. Le flou réel de KWin et
  ce que le verre consomme restent à juger là-bas.
- Micro et caméra utilisés : Linux seulement, et jamais essayés avec un vrai micro ni une vraie webcam. Quand une application
  passe par PipeWire pour filmer, l'encoche dit « Caméra en service » sans la nommer.
- Jour et nuit : vérifié avec un faux Plasma (réglages écrits puis rendus à l'identique, images fabriquées), jamais sur un
  vrai KDE, et pas encore installé. Avant Plasma 6.5, pas de passage automatique du thème ; le fond suit alors le thème. Un fond en diaporama
  ou animé n'a pas de versions jour et nuit. Quand KDE change de thème, il remplace icônes et couleurs réglées à part.
  Windows : la barre suit le thème clair ou sombre, mais ne le change pas.
- Guide qu'on essaie en lisant, réglages réécrits, titres et mesures qui se partagent mieux la place, encoche fondue dans la barre
  pleine et matière dépolie : vérifiés par tests et rendus hors écran, pas encore installés ni essayés sur un vrai KDE.
  « Couper le son » depuis le guide dépend de la fenêtre que KDE dit active à ce moment-là.
- « Tout en haut » et « Tout en bas » partagent leur ligne avec l'encoche : au-delà de quelques fenêtres, pas de place pour les titres.
- Refonte visuelle de la 0.4.0 (couleurs, Alt+Espace, panneaux, guide, réglages, moniteur, explorateur) : vérifiée par tests et rendus hors écran, en
  clair et en sombre, pas encore installée. La fluidité des animations reste à juger sur un vrai écran.
- Panneaux sans cartes, fil de lumière, contraste du verre, `/` dans la recherche et goûts qui suivent d'une barre toute prête à l'autre (0.6.0) :
  vérifiés par tests et rendus hors écran, pas encore installés. Le contraste est calculé sur la clarté moyenne du fond d'écran : sur une tache
  très claire ou très sombre, le texte reste lisible mais les mots secondaires le sont moins. Les outils (fichiers, moniteur, notes) gardent un fond plein.
- Thèmes et nouvelles pages de réglages : vérifiés par tests et rendus hors écran, pas encore installés. Un thème change Lucarne et
  ses outils, pas les autres applications ni les icônes.
- Accueil du premier lancement, astuces, réglages en deux niveaux et nouveaux styles (0.7.0) : vérifiés par tests, rendus hors écran et une vraie barre
  dans un bureau X11 sans écran, pas encore installés ni essayés par un débutant. Sur KDE, Alt+Espace appartient souvent à KRunner : l'accueil annonce alors
  Meta+Espace. Les applications épinglées d'office se limitent à une courte liste de noms connus.
- Styles et « Ma barre » : vérifiés par tests et rendus hors écran, pas encore installés. Sous Windows, « Façon Mac »
  montre le nom de l'application, sans ses menus.
- Menus des applications : vérifié avec un faux KWin et un faux menu, jamais sur un vrai KDE, et pas encore installé. Il faut
  relancer Lucarne (et `./install.sh` si tu la compiles), puis les applications déjà ouvertes, à l'allumage comme à la coupure du réglage. Surtout les applications KDE et Qt : beaucoup d'autres
  ne publient pas leurs menus. Les raccourcis clavier ne sont pas écrits à côté des commandes.
- Verre liquide : seul le fond d'écran est courbé, jamais une fenêtre, car KWin ne donne à une application que le flou de ce qu'elle
  recouvre. Il demande une même image sur tous les écrans, en « Mise à l'échelle et recadrée » ; sinon (diaporama, fond animé, autre
  cadrage), la barre reste dépolie. Les icônes posées sur le bureau et les autres panneaux ne se voient pas à travers. Pendant qu'on déplace une
  fenêtre, le fondu attend qu'on la lâche ou qu'elle touche la barre. Vérifié par tests, rendus hors écran, et pour la place des fenêtres avec KWin 6.8.4 sans
  écran ; pas encore installé ni jugé sur un vrai KDE, consommation comprise.
- Windows : pas de flou derrière une fenêtre, donc un fond plein dès qu'il y en a une dessous ; le verre liquide y est compilé, jamais essayé ; le clic au bord de l'écran n'y atteint pas les icônes.
- Logo des jeux et des programmes Windows (Steam, Proton, Wine) : pris dans la fenêtre quand le thème d'icônes n'a rien. Vérifié avec de fausses
  fenêtres de jeu sous KWin 6.3 sans écran, jamais avec un vrai jeu, et pas encore installé. Une fenêtre qui n'a aucun logo garde son initiale.
- Miniatures, pastilles et bureaux virtuels : KDE seulement.
- Bureaux virtuels, panneau « Bureaux » et envoi d'une fenêtre : essayés avec KWin 6.8.4 et 6.3 sans écran, pas encore installés.
  Le panneau montre 12 bureaux au plus, la rangée « Bureau 1 2 3 » les 8 premiers.
- Pas encore essayé sur un vrai KDE : l'aperçu d'application qui s'efface en entier, Meta+Tab validé en relâchant Meta,
  la hauteur juste avec deux écrans de tailles différentes. Vérifié en revanche dans un compositeur Wayland sans écran (Sway).
- Champ « Ajouter… » du centre : vide, il rend le clavier trois secondes après le départ de la souris ; avec un texte commencé, il le garde jusqu'à Entrée ou Échap.
- Une barre par écran : Linux seulement, et pas encore essayé sur un vrai KDE à deux écrans, seulement sous Sway. Chaque barre montre
  toutes les fenêtres, y compris celles des autres écrans. Alertes et notifications s'affichent sur chacune. Sous Windows, une seule barre.
- Agendas en ligne : un changement fait ailleurs met jusqu'à un quart
  d'heure à arriver (cinq minutes en ouvrant le calendrier), plus le délai du fournisseur. Certains comptes professionnels ou scolaires cachent
  l'adresse secrète. Répétitions par numéro de semaine ou de jour dans l'année : seule la première date s'affiche. Période lue : deux mois
  en arrière, treize en avant. Lecture essayée avec un agenda public de Google.
- Réglages typés, fichier partagé sans conflit et reprise des anciens réglages : vérifiés par tests et en lançant la barre dans un bureau sans écran, pas
  encore installés. Sous Windows, vérifiés à la compilation seulement. Une version antérieure (0.4) relit ce fichier.

## Compiler

    cargo build --release
    cargo build --release --target x86_64-pc-windows-msvc    (sous Windows ; compilé avec MinGW, il s'arrête au lancement)
    ./packaging/lecteur.sh && ./packaging/appimage.sh dist

Publier une version : changer `version` dans `Cargo.toml` et fusionner dans `main`. GitHub teste, fabrique l'AppImage et le
setup, puis les publie. Sans nouveau numéro, rien n'est publié.

Plusieurs idées (barre qui sort depuis la souris, îlots qui se penchent vers elle, lumière au clic, recette du verre) viennent de
[Smooth](https://github.com/fursonek/smooth) ; aucun code n'en est repris.

L'idée du menu des applications dans la barre vient de [Lickintosh](https://github.com/kelian-4/lickintosh), sans code repris.

Polices : Inter (OFL, modifiée : ses chiffres de largeur fixe servent d'office), Geist, Plus Jakarta Sans et IBM Plex Sans (OFL) et Phosphor (MIT). Noms des émojis : Emojibase (MIT), licences dans `assets/`.
