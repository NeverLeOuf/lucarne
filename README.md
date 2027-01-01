# Lucarne

**Ce que tu viens de créer arrive dans ta main.**

Une capture, un export, un téléchargement : l'encoche te le tend. Tu le glisses dans une conversation, tu le retouches, ou tu l'épingles devant toi.

**Linux et Windows 11** · légère, et calme au repos

![La Journée](docs/hub.png)

## Cinq gestes

- **Tu captures l'écran.** L'image arrive dans l'encoche. Tu la glisses, tu la retouches, ou tu cliques « Épingler ».
- **Tu copies « jeudi 15h chez le dentiste ».** L'encoche propose « Ajouter à l'agenda ». Un clic, et c'est dans ta journée. Une adresse propose « Itinéraire », un numéro de colis « Suivre le colis ».
- **Tu copies deux fois un lien.** Le QR code descend. Ton téléphone le lit, sans câble.
- **Tu t'enregistres.** L'encoche dit « Prise en cours ». Les messages attendent la fin, puis une phrase les résume.
- **Ta visio approche.** « Rejoindre » apparaît dans l'encoche. Un clic ouvre la réunion.

L'encoche tient aussi ta journée, tes notifications et tes contrôles. Pour chercher, calculer ou ouvrir : la touche indiquée plus bas, selon ton bureau.

## Installer

Tout est sur la page des [versions](https://github.com/NeverLeOuf/lucarne/releases/latest), rien à compiler. La version publiée est la **0.41.0**.

- **Arch Linux et CachyOS** : dans CachyOS Package Installer, active AppImage dans les réglages, puis « From GitHub… » et colle
  `https://github.com/NeverLeOuf/lucarne`. Il cherche ensuite les mises à jour tout seul. Sur Arch sans cet installeur, prends l'AppImage comme ci-dessous.
- **Autres Linux** : `Lucarne-x86_64.AppImage`. Ouvre-la avec [Gear Lever](https://flathub.org/apps/it.mijorus.gearlever), qui la range
  dans le menu et trouve seul les versions suivantes. Avec [AM](https://github.com/ivan-hc/AM), l'adresse du dépôt suffit :
  `am -e https://github.com/NeverLeOuf/lucarne lucarne`, puis `am -u`. Après une mise à jour, relance Lucarne : la nouvelle
  prend la place de l'ancienne.
- **Windows** : `Lucarne-Setup.exe`, sans droits d'administrateur. Lucarne demande ensuite à GitHub, une fois par jour, s'il y a
  mieux ; Réglages, Version, « Installer ».

### Vérifier le fichier

Chaque version publie [`SHA256SUMS`](https://github.com/NeverLeOuf/lucarne/releases/latest/download/SHA256SUMS) à côté des fichiers.

- **Windows** (PowerShell) : `Get-FileHash .\Lucarne-Setup.exe` doit donner la valeur de la ligne `Lucarne-Setup.exe`.
- **Linux** : `sha256sum -c SHA256SUMS --ignore-missing`
- **Origine** : `gh attestation verify Lucarne-Setup.exe -R NeverLeOuf/lucarne` prouve que le fichier sort bien de ce dépôt
  ([GitHub CLI](https://cli.github.com), connecté à un compte).

### Si Windows proteste

Le setup n'est [pas encore signé](#code-signing-policy).

- **SmartScreen**, « Windows a protégé votre ordinateur » : « Informations complémentaires », puis « Exécuter quand même ».
- **Smart App Control activé** : il n'y a pas de bouton pour passer outre. Ne le désactive pas. Attends-toi à ce qu'il bloque Lucarne
  tant que la signature n'est pas en place. Il se trouve dans Sécurité Windows, « Contrôle des applications et du navigateur ».

Au lancement, l'AppImage pose une copie dans `~/.local/share/lucarne/app` : le bureau n'accorde les miniatures et les menus qu'à un
programme qui ne change pas de place.

Avec les sources : `./install.sh`, puis `lucarne`. `./install.sh --remove` défait tout ; à faire avant de passer à l'AppImage.

**Bureau KDE assorti** (sombre Encre, police Inter, flou des fenêtres) : `./packaging/bureau.sh appliquer`. La première fois, une copie de tes réglages est gardée. `./packaging/bureau.sh revenir` remet tout comme avant. Ça ne change ni la fréquence de l'écran ni le VRR.

## Questions fréquentes

**Lucarne modifie-t-elle des fichiers système ?** Pour s'installer, non : sous Windows tout va dans ton compte, sans droits
d'administrateur ; l'AppImage travaille dans ton dossier personnel. « Remplacer la barre » change des réglages du bureau et les rend à la
fermeture ; « Agents IA » ajoute quelques lignes aux réglages de ton agent. Une exception, sous Linux et seulement si tu cliques : pour
recevoir des fichiers du téléphone derrière un pare-feu (`ufw` ou `firewalld`), Lucarne demande ton mot de passe et ajoute des règles
limitées au réseau local. La désinstallation ne les retire pas. Sous Windows, ce que le pare-feu demande pour ce partage n'a jamais été vu.

**Ralentit-elle mes jeux ?** Ce n'est pas mesuré : aucune comparaison d'images par seconde, avec et sans Lucarne, ni rien sur un vrai PC
Windows. Mesuré au repos, sur la 0.41.0, pendant 60 secondes dans un KWin virtuel : 0,02 s de processeur et 53 Mio de mémoire (PSS).

**Comment la désinstaller proprement ?** Si « Agents IA » est allumé, coupe-le d'abord.
- AppImage : `./Lucarne-x86_64.AppImage remove` (ou `lucarne remove` avec AM), puis supprime l'AppImage.
- Windows : Paramètres, Applications installées. Essayé à chaque version sur les machines de GitHub, jamais sur un vrai PC.
- Depuis les sources : `./install.sh --remove`.

Tes notes et tes réglages restent, ainsi que les mots de passe et les clés 2FA rangés dans le trousseau du système.

## Les raccourcis

| Pour | Windows | KDE |
|---|---|---|
| Toutes tes applications | Win | Meta, avec « Remplacer la barre de KDE » |
| Palette : actions, calculs, réglages | Alt+Espace | Alt+Espace avec « Remplacer la barre de KDE », sinon Meta+Espace |
| Tes copies | Win+V | Meta+Ctrl+V |
| Aller à ce qui t'attend, puis revenir | Win+Entrée | Meta+Entrée |
| QR code d'un lien, résultat d'un calcul, ou note | copier deux fois | copier deux fois |
| Ouvrir l'icône n° 1 à 9 | (celles de Windows) | Meta+1 à 9 s'il est libre, sinon Meta+Alt+1 à 9 |

Sous KDE, huit lettres en plus, avec **Meta+Ctrl** : `J` ta journée, `V` tes copies, `P` les contrôles, `I` capturer une zone, `K` focus de 25 minutes, `Z` silence,
`B` cacher les barres, `O` les réglages. Rien à retenir : `?` dans la recherche les montre tous, avec tout ce que Lucarne sait faire.

Sur un autre bureau que KDE, associe un raccourci à `lucarne search`, un à `lucarne launcher` et un à `lucarne go` (l'aller-retour).

## L'encoche

**Journée.** Le prochain rendez-vous, la météo, sept jours, tes tâches et tes notes. Un seul champ : « Dentiste demain 16h », « acheter du pain »,
« minuteur 10 min ». Chaque ligne se modifie d'un clic, et tout ce qui s'efface s'annule pendant sept secondes. « Calendrier » déplie le mois. La musique, le
minuteur et les fichiers gardés n'apparaissent que s'il y en a.

**Notes.** À côté des tâches : « + Nouvelle » en commence une, « Supprimer » la retire, avec sept secondes pour changer d'avis. Rien n'y entre tout seul : il faut cliquer « Noter » sur un texte
déposé, « Garder en note » après une double copie, ou `Ctrl+N` sur une copie, et chacun fait sa propre note.

**Notifications.** Celles que tu as manquées. Un code reçu, en chiffres ou avec des lettres (« K7X-Q2P »), se copie d'un clic. Si un mail annonce un code sans le montrer,
« Ouvrir le mail » mène à ta boîte.

Une notification descend même quand la barre est cachée. Devant un plein écran, ou quand l'encoche est déjà ouverte, elle attend jusqu'à trois minutes. Un jeu laissé ouvert derrière une autre fenêtre ne la retient pas. Un clic mène à l'application qui l'envoie (ou l'ouvre), dans l'encoche comme dans la liste, où « Copier » apparaît au survol. Tant que la souris est dessus, elle reste, et un message trop long se lit en entier juste
dessous. Un clic du milieu la range, sans toucher à la musique. Si elle vient d'un programme sans fenêtre, la liste copie le message et le dit.
Une notification urgente, que KDE garde à l'écran jusqu'à ce qu'on la ferme, quitte l'écran dès que Lucarne l'a montrée ; elle reste dans la liste. Si elle a des boutons, sa bulle reste, parce que Lucarne ne les montre pas : la ranger dans la liste la ferme aussi.

**Pendant ton absence.** Après une partie, un film ou une session verrouillée d'au moins une minute, une phrase résume : « 2 livrables prêts, 1 notification, rendez-vous dans
40 min ». Un clic mène au plus pressé. S'il n'y a rien à dire, rien ne s'affiche.

**Copier, c'est agir.** Copie « jeudi 15h chez le dentiste » : l'encoche propose « Ajouter à l'agenda » pendant dix secondes. Il faut un jour et une heure. Une adresse avec un numéro et un code postal propose « Itinéraire ». Un numéro de suivi Colissimo, Chronopost, Mondial Relay, DHL, UPS ou Amazon propose « Suivre le colis ». Un clic ouvre la carte ou le suivi ; rien ne part sans ce clic. Copie le chemin d'un fichier encore sur ce disque, ou plusieurs lignes (`- ` ou `* `, `~/…`, `file://…`, ou un lien `[nom](file://…)`) : le fichier, ou tout le lot, passe dans ta main, prêt à glisser. Sur un lot, « Copier » place les fichiers dans le presse-papiers : `Ctrl+V` les colle dans le navigateur ou Discord. Un dossier, un chemin réseau, un fichier introuvable ou un lot déjà en main ne change rien. Tout se lit sur le PC. Sur l'iPhone, ouvre KDE Connect et envoie le presse-papiers : iOS ne le laisse pas partir tout seul en arrière-plan. Dès que ce texte arrive sur le PC, c'est le même geste.

**Copier deux fois, c'est agir.** `Ctrl+C` deux fois de suite, sur la même sélection :
- un lien descend en QR code, à viser avec le téléphone. Il s'en va tout seul, ou en refaisant le geste ;
- un calcul (« 12,50 € + 3,20 € »), une colonne de nombres, un prix dans une autre monnaie (« $49.99 ») ou une mesure (« 5 miles ») donne son résultat ; un clic le copie ;
- un autre texte propose « Garder en note » pendant quatre secondes. Rien n'est noté sans un clic sur ces mots, et `Annuler` le retire. Un clic ailleurs sur l'encoche l'ouvre normalement.

**Tes copies.** Entrée colle, et `Alt+1` à `Alt+9` collent la ligne du même numéro (tiens Alt : les chiffres s'affichent). Un lien s'ouvre avec « Ouvrir », ou `Ctrl+O`. Une image ou un fichier se tire
vers une autre application.

Les deux copies doivent se suivre en moins d'une demi-seconde. Il faut que « Presse-papiers » soit allumé dans les réglages. Les mots de passe signalés par ton gestionnaire sont ignorés. Le QR code et les
calculs se font sur le PC ; seuls les cours des monnaies viennent d'Internet.

**L'aller-retour.** Meta+Entrée (Win+Entrée sous Windows) mène à ce que l'encoche annonce : la question ou la réponse d'un agent, ou le dernier message reçu depuis moins d'un quart d'heure. La même touche ramène à
la fenêtre que tu avais quittée, et refait le trajet tant que rien de neuf n'attend. Limites : pour un message, l'application s'ouvre, pas la conversation précise ; une application réduite à son icône
n'a pas de fenêtre où aller.

**Jusqu'au bon onglet** (KDE). Si le message vient d'une page Web, Meta+Entrée mène à son onglet, même quand le navigateur est déjà devant. Tant que la bulle est à l'écran, rien à installer : Lucarne la clique pour toi. Ensuite, le navigateur l'a oubliée : l'onglet se
retrouve avec l'extension de KDE, [Plasma Integration](https://chromewebstore.google.com/detail/plasma-integration/cimiefiiaegbelhefglklhhakcgmhkai) (paquet `plasma-browser-integration`). Sans elle, Lucarne ramène le navigateur et nomme le site. Elle sert aussi à retrouver l'onglet de T3 Code.

Limites : la même touche ne ramène pas à l'onglet d'avant dans la même fenêtre ; Firefox ne dit pas quel site a écrit, donc seule la bulle encore à l'écran y mène ; Windows ramène la fenêtre, pas l'onglet.

**Dans ta main.** Ce qui vient de finir reste dix secondes dans l'encoche, et tant que la souris est dessus : un téléchargement, une vidéo ou un son exporté, une capture d'écran. Glisse-le dans une conversation, ou clique :
« Ouvrir », « Extraire » pour une archive (dans un dossier neuf à côté, sans rien remplacer), « Retoucher » pour une capture (flouter, alléger, copier le texte), « Voir le dossier » pour un programme, « Copier » pour plusieurs fichiers. Un clic sur ce mot agit ; un clic ailleurs ouvre l'encoche, et le fichier reste dans ta main. Devant un plein écran, il attend jusqu'à trois minutes. L'encoche dit le nom du fichier et le geste à faire.
Lucarne regarde Téléchargements, Vidéos, Images et Musique, avec leurs dossiers de projet sur deux niveaux. Les fichiers de travail d'un logiciel et la suite d'un rendu image par image ne s'annoncent pas. Un chemin copié, lui, passe dans ta main (voir « Copier, c'est agir »).
Limites : un export rangé hors de ces dossiers n'est pas vu ; une archive protégée par un mot de passe ne s'extrait pas d'ici ; un dossier réglé sur ton dossier personnel entier est ignoré. Une capture seulement copiée est reconnue si « Presse-papiers » est allumé : sous KDE par la marque de Spectacle, sous Windows quand Win+Maj+S ou l'Outil Capture laisse l'image sans texte. La première copie d'une capture se propose tout de suite, pas seulement la suivante. Cette partie Windows est compilée et vérifiée par les essais de GitHub, jamais vue sur un vrai PC.

**C'est fini** (KDE). Une commande longue se termine dans un terminal que tu ne regardes plus : l'encoche dit « cargo build a fini » ou « a échoué », avec sa durée. Meta+Entrée ou un clic y ramène, jusqu'au bon onglet de Konsole.
Rien à installer ni à régler. Moins de quinze secondes, Ctrl+C ou un terminal devant toi : rien ne s'affiche. Seul le nom de la commande est montré (« cargo build », « rendu.py »), jamais le reste de la ligne. Un logiciel à fenêtre lancé depuis le terminal ne s'annonce pas quand tu le fermes. Lucarne regarde une fois, quand tu quittes le terminal, puis dort jusqu'à la fin.
Limites : lancée après ton départ (par un autre programme), une commande n'est pas suivie ; dans tmux ou par SSH, c'est la session entière qui compte ; « a échoué » demande un noyau Linux 6.15 ou plus récent, sinon, ou pour des commandes enchaînées par « | », l'encoche dit « a fini ». Pas encore sous Windows.

**Prise protégée.** Tu t'enregistres (un film ou un son s'écrit dans Vidéos, Images, Musique ou Téléchargements pendant qu'un micro, une caméra ou l'écran est pris) : l'encoche dit « Prise en cours », et plus aucune annonce de Lucarne ne passe. Sous KDE, les bulles du bureau attendent aussi. Les messages attendent dans la liste ; à la fin, une phrase les résume. Un code de connexion passe quand même, et KDE montre toujours ses urgences. S'il reste moins de 5 Go sur le disque, l'encoche le dit pendant qu'il est encore temps.
Limites : un enregistrement rangé hors de ces dossiers n'est pas vu ; un export pendant un appel compte aussi pour une prise. Sous Windows, les bulles du système s'affichent toujours : aucun réglage public ne permet à un programme de les taire. Fermer le fichier d'enregistrement ne prévient pas toujours Windows : Lucarne revérifie alors, environ une fois par seconde, tant que la prise dure. La caméra et le partage d'écran se lisent dans le registre de confidentialité ; cette partie est compilée, jamais vue sur un vrai PC.

**Focus.** « focus 25 » dans la recherche, ou « Focus 25 » dans la Journée. L'encoche compte en minutes, sans rien qui bouge, et tout attend de la même façon. À la fin : « Focus terminé : 2 notifications ». Sous Windows, les bulles du système s'affichent toujours.

**Une seule chose joue à la fois.** Une vidéo démarre, ta musique se met en pause, puis reprend une dizaine de secondes après la fin. Relancée à la main, elle n'est plus touchée. Une vidéo mise en
pause au milieu ne relance rien, et la musique attend aussi si ton micro sert.

**Contrôles.** En haut, les gestes fréquents : Wi-Fi, Bluetooth, micro, lumière de nuit, veille, silence, son, et la luminosité si l'écran a besoin d'une main.
Au milieu, l'état du PC en une phrase, sans chiffres (un clic ouvre le Moniteur) ; le téléphone n'apparaît que s'il est à portée. En bas : Réglages, Verrouiller, Éteindre.
Le « › » d'un bouton mène à ses détails. Sous Linux, la luminosité marche aussi sur un écran de bureau (Dell, etc.), sauf si un capteur de lumière gère déjà l'écran.
L'énergie se règle toute seule : Performance dès qu'un jeu est en plein écran ou qu'un travail lourd tourne (`cargo`, `rustc`, `ffmpeg`, `blender`, `kdenlive`, `resolve`), Économie seulement
sur un portable sous 25 % et hors charge, Équilibré le reste du temps. Capture et copies restent dans la recherche et l'encoche. Quitter Lucarne est dans les Réglages.

Repliée, elle dit ce qui se passe : musique, minuteur, rendez-vous proche, agent IA qui attend, micro ou caméra en service. « Micro : Discord » se coupe d'un clic, et « Micro coupé »
se rouvre de même. Pendant un partage d'écran, elle masque ce
qui est privé.

## La recherche

![La recherche](docs/search.png)

**Alt+Espace, la palette** : au repos, ce qui vient d'arriver dans ta main, la dernière image copiée, un micro en service, un minuteur ou une visio à rejoindre, puis tes dernières actions et de quoi commencer à taper ; aucune icône d'application. Sur une page de connexion, le code du site s'y propose aussi. Entrée colle le calcul, la conversion, la copie ou le code dans la fenêtre d'où tu venais, et lui rend le clavier. Échap ferme et rend le clavier, sans coller. **La touche Windows, le lanceur** : tes applications épinglées et ce qui
vient de servir, en grille. Clic droit : épingler, ou une action de l'application. En bas : Verrouiller, Veille, Redémarrer, Éteindre. Dans les deux, tape : la recherche est la même.

| Tape | Effet |
|---|---|
| un nom | application, fichier, fenêtre ouverte, réglage |
| `245 * 19%`, `10 km en miles`, `50 € en USD`, `50 USD` | calcul, conversion, monnaie au cours du jour |
| `dans 45 jours` | dates |
| `minuteur 10 min`, `Gym ven 7h`, `todo Pain` | minuteur, rendez-vous, tâche |
| `/couleur`, `/son`, `/thème` | la pipette, ou un réglage sans quitter le clavier |
| `?` | tout ce qu'elle sait faire |

Tab filtre par sorte. Ctrl+K : tout ce qu'on peut faire d'un résultat. Alt+1 à 9 ouvre directement.

## La musique

Un clic sur le morceau dans l'encoche ouvre la pochette et les paroles, si tu les as activées. Si le site des paroles ne répond pas, Lucarne réessaie toute seule. La ligne chantée grandit, et chaque mot se remplit de blanc puis se soulève un instant ; les autres s'effacent, sans cadre autour. Le fond est un dégradé fixe aux deux couleurs de la pochette, dans les coins arrondis de l'encoche. La pochette reste seule, sans pastille. Les paroles viennent d'abord mot à mot, sinon ligne à ligne. Un clic sur une ligne y saute, la molette
relit, et le texte reprend sa place trois secondes après. Encoche fermée, ou paroles absentes : rien ne s'anime de plus.

## Glisser vers l'encoche

Une image prise sur une page Web ou dans Discord est récupérée en entier, pas seulement son adresse. Un lien vers une image, son chemin sur ce PC, ou sa page GitHub ou Wikipédia marchent aussi. Si le site ne la donne pas, l'encoche le dit.

Pour un lien seul dont le nom ne dit rien, Lucarne demande au site si c'est une image, sans ouvrir la page. Un site qui refuse la question laisse le lien en texte. Les images AVIF et HEIC restent des liens.

![L'encoche qui s'ouvre](docs/aimant.png)

- **Une image** : alléger, convertir, lire le texte, flouter une zone, **épingler** devant tes fenêtres. Le résultat se tire aussitôt vers une autre application.
- **Un agenda** (`.ics`, `.zip`) : l'ajouter à tes rendez-vous.
- **Un QR code 2FA**, ou l'export d'une autre application : « Ajouter le code 2FA », puis « Supprimer l'image ».
- **Tout le reste** est gardé sous la main dans la Journée, et se tire vers une autre application.
- **Lâché sur un téléphone à portée**, il y part.

**Épingler une image.** Sur l'annonce d'une capture ou d'un export, dans l'étagère de l'encoche ou sur une image du presse-papiers dans la recherche, clique « Épingler » pour la garder flottante au-dessus de tes fenêtres (jusqu'à quatre à la fois). L'image naît du bouton, puis grandit jusqu'à sa place. Glisser la déplace, la molette ajuste sa taille, double-clic, Échap ou la croix au survol la ferment. Échap ne ferme qu'après un clic sur l'image, sans prendre la place de l'application devant. Rien n'est gardé à la fermeture de Lucarne, et elle se cache au partage d'écran si le reste de Lucarne l'est déjà. Sous Windows, compilé et vérifié par les essais de GitHub, jamais vu sur un vrai PC.

## Codes de connexion (2FA)

Le coffre calcule les codes à 6 chiffres de la connexion en deux étapes. Alt+Espace, puis `2fa` ou le nom du site. Quatre façons d'en ajouter :

- **Affiché à l'écran** : « Lire un QR code ». L'encoche se retire et lit l'écran. Si elle ne le trouve pas, elle te laisse l'encadrer. Sous Linux, il faut Spectacle, ou grim et slurp. Sous Windows, pas de cadre : affiche le QR code en grand.
- **Reçu du téléphone** : envoie une capture du QR code par KDE Connect ou LocalSend ; l'encoche s'ouvre et propose « Ajouter le code 2FA ».
- **Un export** : Google Authenticator (QR codes, plusieurs à la fois), Mots de passe d'Apple (`.csv`, ou `.zip` de l'iPhone), 2FAS, Aegis, Bitwarden, Proton Pass. Il ne doit pas être
  protégé par un mot de passe. Des mots de passe d'Apple, seul le code est repris.
- **À la main** : la clé que le site affiche, ou un lien `otpauth://` copié.

Ensuite, Lucarne propose d'effacer l'image ou le fichier **pour de bon** : ni corbeille, ni miniature du bureau (sous Windows, une miniature peut rester). Pense à l'effacer aussi du téléphone.

L'encoche ne montre plus le code toute seule : une page de connexion, une Passkey, un SMS ou une invite sur le téléphone se ressemblent trop. Ouvre Alt+Espace : si la page devant toi demande un code, il est déjà en tête. Sinon, tape `2fa` ou le nom du site. Entrée le colle, et il quitte le presse-papiers après une minute. Les clés vivent dans le
trousseau du système (KWallet, GNOME Keyring, Gestionnaire d'identification de Windows), jamais dans un fichier de Lucarne.

## Agendas

| Agenda | Voir | Ajouter, modifier, supprimer |
|---|---|---|
| **iCloud** | oui | oui, avec un mot de passe pour application |
| **Google Agenda** | oui, par un lien | dans Google, que Lucarne ouvre déjà rempli |
| **Lien** (`webcal://`, `.ics` : Outlook, école, club…) | oui | non |
| **Fichier `.ics` ou `.zip`** | une copie, sans mise à jour | non |

L'assistant ouvre les bonnes pages et reconnaît ce que tu copies. Sans connexion, un ajout attend et part plus tard. Un cadenas marque ce qui se lit seulement, et dit pourquoi.

Si un rendez-vous porte un lien Google Meet, Zoom, Microsoft Teams ou Jitsi (`meet.jit.si`), l'encoche montre le décompte et « Rejoindre » de cinq minutes avant à dix minutes après le début ; un clic ouvre le navigateur. Un lien Outlook enveloppé (`safelinks.protection.outlook.com`) est d'abord déplié. Il reste aussi « Rejoindre » sur sa ligne dans la Journée ce jour-là, y compris pendant une prise ou un Focus. Un schéma autre que `http` ou `https` est refusé, avec « Adresse refusée ».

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

## Téléphone

- **Fichiers, photos, liens**, sur le même Wi-Fi, sans câble ni compte : installe [LocalSend](https://localsend.org) sur le téléphone. Sous Linux, KDE Connect marche aussi.
  Rien n'est écrit sans « Recevoir ».
- **Écran de l'iPhone** (Linux) : si [UxPlay](https://github.com/FDH2/UxPlay) est installé, un bouton apparaît dans les Contrôles. Sur l'iPhone : Centre de contrôle, « Recopie de
  l'écran », « Lucarne », puis le code affiché.

## Agents IA

L'encoche suit Claude Code, Codex et Antigravity quand ils travaillent sur le PC : elle prévient quand l'un d'eux t'attend ou a fini, et un clic mène à son terminal. Aucune clé,
aucun compte. Dans [T3 Code](https://github.com/pingdotgg/t3code), l'annonce dit « Livrable prêt dans T3 Code » ou « En attente de validation », avec un son, même barre cachée ; un clic ramène la fenêtre
où il est déjà ouvert, sans jamais en ouvrir une autre. Si son onglet est derrière un autre, Lucarne ramène le navigateur et te le dit : sans l'extension de KDE, elle ne change pas d'onglet à ta place. Rien n'est lu de tes conversations. Sous Linux, un agent que Lucarne ne connaît pas y est suivi aussi, sans détail : « À toi dans T3 Code ».
Quand Claude Code demande un accord dans T3 Code, clique sur l'annonce : tu lis la commande entière, puis « Autoriser » ou « Refuser ». T3 Code garde sa propre demande, et la première réponse vaut.
Une demande trop longue pour être lue en entier se règle dans T3 Code. Un fil réglé sur l'accès complet ne demande jamais rien.
À allumer dans les réglages, « Agents IA » : quelques lignes s'ajoutent aux réglages de l'agent, et repartent quand tu coupes.
Un autre outil peut se signaler avec `lucarne agent start|wait|done|end "Nom" "détail"`.

## Régler

Une page, un aperçu en direct. **Trois styles** : Lucarne (une encoche flottante et une barre d'icônes, qui s'effacent devant une fenêtre et reviennent au bord), Dock (menus de l'application, encoche et état du PC sur une fine
barre en haut, grand dock en bas), Îlots flottants (trois îlots de verre décollés du bord, en bas ou en haut : applications, encoche, état du PC). **Trois
thèmes**, chacun clair et sombre, et les **sons** : oui ou non. Le style décide du reste, et les animations suivent le réglage du système. La taille suit
l'échelle du système, le verre dépoli vient quand le bureau sait flouter (sinon le fond se densifie tout seul), chaque écran branché porte sa barre sous
Linux, et le son suit le casque Bluetooth qui se connecte, en revenant où il était quand il s'en va : rien de tout ça ne se règle.
Les paroles d'une chanson s'allument et se coupent dans le lecteur de musique.

**Au premier lancement**, Lucarne se pose à côté de ta barre habituelle, sans y toucher. « Remplacer la barre », dans l'accueil, au clic droit ou en haut des réglages, lui donne la place. Une installation
déjà en place ne change pas.

« Remplacer la barre de KDE » range celle de Plasma, et Lucarne répond aux touches (Alt+Espace compris) et à la molette de volume à sa place : un petit cran au lieu du « pop », et le niveau dans
l'encoche, même devant un plein écran. Réglages de Plasma et barre reviennent dès que Lucarne se ferme. Même tuée net : un second processus minuscule,
endormi, rend alors la barre du bureau (KDE ou Windows) en deux ou trois secondes. `lucarne restore` la remet à la main.

**Presse-papiers.** Entrée colle la ligne choisie là où tu écrivais, Maj+Entrée sans mise en forme, Ctrl+Entrée copie seulement. Les terminaux reçoivent leur propre raccourci (Ctrl+Maj+V).
Si rien ne peut recevoir le texte, il reste copié et l'encoche le dit. Une application qui demande ton attention saute une fois et prend un point ambre.

**Îlots flottants.** Le verre prend la teinte de ton fond d'écran. L'icône survolée grandit et ses voisines s'écartent ; un îlot se gonfle un peu sous la souris et cède à l'appui.
À droite, la météo ouvre ta journée (si tu l'as activée) et un anneau montre l'effort du PC, sans chiffre ; un clic ouvre le Moniteur. Il passe à l'ambre au-delà de 90 %.

**Chaque état s'ouvre chez lui** (Îlots flottants et Dock). Météo, batterie, notifications ou heure : leur panneau sort au-dessus de l'icône cliquée, sans onglets, comme le réseau et le son.
L'encoche garde ce qui se passe maintenant et ses trois onglets.

## Vie privée

- Sous Linux, aucune connexion par défaut. Sous Windows, une demande par jour à GitHub pour les mises à jour (réglable). Météo (Open-Meteo), paroles (Better Lyrics, sinon LRCLIB), monnaies (Frankfurter)
  et agendas ne se connectent que si tu t'en sers.
- Les images reçues ou déposées sont lues sur place pour y chercher un QR code 2FA. Rien ne quitte le PC.
- Mots de passe pour application et clés 2FA : dans le trousseau du système. Adresses d'agenda : dans `~/.config/lucarne/agendas.json`, lisible par toi seul.
- Tâches, notes et récents : `~/.local/share/lucarne/store.json`, en clair ; n'y garde pas de mot de passe. L'historique du presse-papiers reste en mémoire vive ; ce que les gestionnaires de mots de passe marquent n'y entre pas.
- Pour coller à ta place, Lucarne demande à KDE le droit d'appuyer sur des touches. Elle n'envoie que Ctrl+V ou Ctrl+Maj+V, quand tu choisis une ligne.
- Les vignettes des images copiées ou déposées restent le temps de la session, puis partent ; « Supprimer l'image » efface aussi la sienne.
- Sous Windows, un code ou une notification à l'écran sort des partages et des captures.
- La liste des noms de fichiers, sans leur contenu, est gardée dans `~/.cache/lucarne`.

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

**Status: not active yet, current releases are unsigned.** *La demande à SignPath reste à envoyer : aucune version publiée n'est signée pour l'instant.*

- **Committers, reviewers and approvers:** [NeverLeOuf](https://github.com/NeverLeOuf). Every signed release is approved by hand.
- **Origin:** Windows files are built from this repository by [GitHub Actions](.github/workflows/version.yml), never on a personal computer.
- **Privacy policy:** Lucarne has no account, no telemetry and no server of its own. On Windows it asks GitHub once a day whether a new version exists; this can be turned off in Settings. Every other connection (weather, lyrics, currencies, calendars) only starts when you use that feature. Details: [Vie privée](#vie-privée).
- **System changes:** the first launch leaves the taskbar alone; replacing it takes one explicit click and can be undone. Uninstall from Windows' installed apps.

**Vérifier un fichier**, à partir de la 0.34.1 : voir [Vérifier le fichier](#vérifier-le-fichier).

**Ton antivirus bloque Lucarne ?** Vérifie d'abord le fichier comme ci-dessus, puis envoie-le à [Microsoft](https://www.microsoft.com/wdsi/filesubmission) (« Software developer », « Incorrectly detected ») ; ouvre aussi une [demande ici](https://github.com/NeverLeOuf/lucarne/issues) avec le nom donné par l'antivirus.

## Limites connues

**0.40.0** (quatre réglages en moins) : publiée. « Une barre sur chaque écran », « Le son suit le casque Bluetooth », « Verre dépoli » et
« Taille de l'interface » quittent les réglages et Alt+Espace : ces comportements sont déduits du système. Une ancienne configuration se charge sans
erreur et ses quatre clés sont retirées du fichier. La taille garde la densité de dessin actuelle, multipliée par l'échelle du système (scaling
fractionnaire sous KDE, DPI sous Windows) ; elle ne se choisit plus. Sous Windows, la barre reste sur l'écran principal : une barre par écran n'y est
pas encore faite. Pas encore revérifiée à l'écran sur un vrai PC, ni sous Windows.

**0.41.0** : publiée. Le bureau KDE peut prendre le sombre Encre, Inter et le flou des fenêtres (`packaging/bureau.sh`) ; `revenir` a rendu les fichiers identiques à la copie, et l'écran est resté en 1920×1080 à 360 Hz, VRR automatique. Les Contrôles tiennent en trois niveaux, sans boutons d'énergie ; en y arrivant, le son et la luminosité entrent comme les tuiles, et leur jauge se remplit une fois, puis plus rien ne s'anime ; quand l'encoche change de message, l'ancien s'efface puis le nouveau se pose, sans saut même si un autre arrive en route (vu dans un KWin virtuel avec une notification d'essai, pas encore sur un vrai bureau) ; son coupé, la bulle de volume vide sa jauge et garde le chiffre du niveau ; un jeu en plein écran passe en Performance, puis Équilibré revient. Un éditeur, un terminal ou un lecteur de documents en plein écran ne déclenche pas Performance. La charge lourde suit le nom du processus (`cargo`, `rustc`, `ffmpeg`, `blender`, `kdenlive`, `resolve`), jamais le titre d'une fenêtre. Éveillé reste manuel. Les icônes d'arrière-plan sont sur la barre. `lucarne shelf` et le clic droit Dolphin « Dans ta main » posent le fichier dans l'encoche : une image propose Alléger, une archive Extraire. Un fichier disparu le dit tout de suite. `org.lucarne.Shell`, le script KWin et la liste des fenêtres répondent tout de suite, y compris après un démarrage pendant que la session était verrouillée. Windows n'a pas encore ce fil. L'iPhone associé apparaît dans la Main ; dans les Contrôles, seulement s'il est à portée. Envoyer à l'iPhone le dit s'il n'est pas à portée. Pas de Handoff ni d'iMessage. Au retour d'un plein écran, l'encoche raconte ce qui s'est passé ; une image arrivée montre sa miniature, un clic dessus l'épingle. Sur ce PC, au repos après relance : 3 réveils volontaires en 10 secondes (0,3 par seconde), 30,8 Mio anonymes, PSS 59 Mio tant que le binaire reste en cache. L'écran reste en 360 Hz, VRR automatique, profil Équilibré. Alt+Espace rend le clavier à la fenêtre d'où l'on vient. Entrée colle le résultat ; Échap ferme sans coller. À vide, la palette montre le fichier encore dans ta main, la dernière image copiée, ou un seul geste du moment : couper le micro, arrêter le minuteur, rejoindre la visio. Les paroles de la vue Musique flottent sur le fond teinté, sans cadre : la ligne chantée grandit et se remplit de blanc mot à mot, les plus loin presque effacées. La teinte suit les coins arrondis. Le retour « ‹ Journée » tient dans la marge, sans notice de raccourcis. Encoche fermée, ou vue Paroles fermée : rien de plus ne s'anime. Copier une adresse propose « Itinéraire », un numéro de colis « Suivre le colis », une date « Ajouter à l'agenda ». Copier un ou plusieurs chemins de fichiers encore présents, y compris en liens `[nom](file://…)`, pose le lot dans ta main, prêt à glisser ou à copier d'un coup ; un dossier, un chemin réseau ou un fichier déjà en main est ignoré. Sous Windows, un lien `file://C:\…` ou `file:///C:/…` est lu de la même façon ; jamais essayé sur un vrai PC Windows. Vu à l'écran sur ce PC : deux liens `- [nom](file://…)` affichent `2 fichiers · annie.json…` et « Copier ». Pendant « Dans ta main » ou « Garder en note », un clic hors du mot d'action ouvre l'encoche. « Garder en note » s'efface au bout de quatre secondes. Sur l'iPhone, KDE Connect n'envoie le presse-papiers que si l'app est ouverte et que tu le pousses ; hors de portée, rien n'arrive. Mondial Relay peut encore demander le code postal sur sa page. Au moindre doute, rien n'apparaît. Vu à l'écran sur ce PC : une adresse propose « Itinéraire », un numéro UPS « Suivre le colis », une date « Ajouter à l'agenda ». L'encoche ne s'aimante plus pour un glisser interne, comme une pochette Steam. Taper le nom exact d'une application la met en tête, même si un code 2FA porte le même nom ; si elle est déjà ouverte, Entrée revient à sa fenêtre. Vu sur ce PC : « discord » place la fenêtre Discord en tête, le code juste derrière. « énergie » ou « alimentation » montre le profil en cours ; Entrée passe au suivant, sans fermer. Vu sur ce PC : Équilibré, puis Performance, palette encore ouverte. Le code 2FA ne surgit plus tout seul : Alt+Espace le propose, sur la page ou en tapant `2fa`. Une capture arrivée pendant Blender, Krita, GIMP, Figma, Inkscape ou Kdenlive propose d'abord « Épingler ». Alléger, En WebP ou Flouter remet le fichier transformé dans ta main, sans fermer. Extraire une archive propose ensuite « Ouvrir le dossier ». Alt+Espace comprend « coupe le micro », « perf », « mode jeu », « dernière capture » et « rappelle-moi … ». Windows : compilé, jamais vu sur un vrai PC. Les paroles de la vue Musique suivent les coins arrondis de l'encoche, y compris en haut à gauche, même en changeant d'onglet. La pochette n'a plus de pastille. Le fond est un dégradé fixe aux deux couleurs de la pochette, le défilement se pose en une demi-seconde, et le mot chanté se remplit puis se soulève un instant. Encoche fermée, rien de tout cela ne bouge.

**0.39.0** (épingler) : publiée. Épingle jusqu'à quatre images flottantes (capture, export, étagère, presse-papiers dans la recherche) sans rien garder après la fermeture. L'image naît du bouton « Épingler », y compris au clavier, et reste sur l'écran d'où l'on a cliqué. L'encoche garde le décompte à côté de « Rejoindre » sans le rogner. « Dans ta main » n'annonce plus « à glisser ». Essayée dans un Plasma à part : l'image apparaît sans prendre le clavier, la croix se lit au survol, Échap ferme après un clic, et au repos le processeur se réveille environ une fois par seconde. Pas encore revérifiée à l'écran après les corrections de naissance (encoche fixe, plusieurs écrans). Windows : même contrat, compilé et prévu dans les essais GitHub (`essai-pin.ps1`), jamais vu sur un vrai PC. Sur Windows, Échap ne ferme l'image qu'après un clic et seulement tant que la souris reste dessus ; dès que la souris quitte l'image, Échap revient à l'application devant. Linux sans Wayland : l'image ne s'affiche pas.

**0.38.0** (rejoindre) : pas encore publiée. Reconnaît les liens `https` de Google Meet, Zoom, Microsoft Teams et Jitsi (`meet.jit.si`) dans les agendas `.ics`, CalDAV et Google, y compris derrière un lien Outlook SafeLinks ; vérifiée par des tests automatiques (aucun essai en direct sur un vrai agenda ni sous Windows). Un schéma refusé dit « Adresse refusée ».

**0.37.0** (prise protégée et Focus) : pas encore publiée. Prise : essayée dans un vrai Plasma à part avec un enregistrement ffmpeg et une fausse écoute du micro ; OBS pas encore. À la fin, le bilan de Plasma est refermé au profit de celui de l’encoche, en devinant son numéro : une notification que Plasma s’enverrait à lui-même juste avant pourrait se fermer à sa place. Windows : Dans ta main voit les images copiées, dès la première capture, et les captures de la Game Bar ; la prise protégée suit le micro, la caméra et le partage d'écran, et voit la fin d'un enregistrement même si Windows ne prévient pas à la fermeture du fichier. Un fichier né pendant qu'un autre se termine n'est plus oublié. Lire une copie marquée privée rend toujours le presse-papiers. Les bulles de Windows s'affichent toujours. Compilé et essayé chez GitHub, jamais sur un vrai PC.

**0.36.1** : la bulle d'une notification urgente ne reste plus à l'écran en double. Essayée dans un vrai Plasma à part avec la notification de redémarrage de CachyOS. Pas encore publiée. Windows : rien ne change.

**0.36.0** (c'est fini) : pas encore publiée. Essayée dans un vrai Plasma à part avec Konsole ; les autres terminaux sont reconnus à leur nom, sans avoir été essayés. Windows : rien de nouveau.

**0.35.0** (dans ta main) : pas encore publiée. Les vidéos, sons et images exportés et les captures rejoignent les téléchargements dans l'encoche. Essayée dans un vrai Plasma à part avec un export ffmpeg et une capture Spectacle ; OBS et Kdenlive pas encore. Windows : compilé seulement.

**0.34.1** (identité Windows) : pas encore publiée. Le programme et son setup portent leur nom, leur version et leur éditeur ; chaque version est accompagnée de ses empreintes et d'une preuve d'origine. Un binaire MSVC sans cette identité ne se compile plus. Cela ne remplace pas la signature : l'avertissement de Windows reste jusque-là. Les essais GitHub notent l'état Authenticode sans l'exiger. La publication avec preuve n'a encore jamais tourné : elle ne se vérifie qu'à la première version publiée.

**0.34.0** (à côté, puis à la place) : pas encore publiée. Une nouvelle installation se pose à côté de la barre du système ; l'accueil tient en un geste, sans étapes ni rappel. L'encoche du style Lucarne flotte, décollée du bord, et s'ouvre dès qu'on s'y pose. Huit réglages en moins : forme de l'encoche, coin en haut à droite, police, animations, ouverture au survol (toujours là), aimant (toujours là), raccourci de recherche et paroles (passées dans le lecteur). Qui avait soudé l'encoche au bord la retrouve ainsi dans le style Dock ; le coin en haut à droite est toujours là. À côté de la barre de KDE, l'encoche et l'accueil gardent toute leur place (ils sortaient par le haut de l'écran). Alt+Espace n'est rendu à KRunner que s'il lui a été emprunté. Essayée sur un vrai Plasma à part, avec une barre KDE en bas ; pas avec une barre en haut. Windows : la place au-dessus de la barre des tâches est compilée et vérifiée par un essai, jamais vue sur un vrai PC.

**0.33.5** (filet de sécurité) : pas encore publiée. Ce qui vient de changer est enregistré avant une relance après erreur ou la fermeture de Windows. Sous Windows, la sentinelle est postée avant que la barre des tâches soit cachée, vérifie tous les écrans et relance Lucarne une fois après un plantage. Sous KDE, les raccourcis reviennent même si Plasma ne répond plus, et le script laissé dans KWin est retiré après un arrêt brutal. `lucarne restore` remet la barre sur les deux systèmes (`lucarne kde` marche toujours). Windows : compilé seulement.

**0.33.4** (coupe) : pas encore publiée. Rien ne change à l'écran : près de 400 lignes en moins, les icônes embarquées réduites à celles qui servent, et la carte graphique n'est plus interrogée quand un panneau s'ouvre, seulement dans le Moniteur. Le code Windows réuni (raccourcis simulés, dossiers suivis, choix d'un fichier) est compilé, pas essayé sur un vrai PC.

**0.33.3** (repos) : pas encore publiée. Sous Linux, sur un bureau d'essai avec un lecteur en pause, trois fois moins de réveils du processeur (4,3 à 1,4 par seconde) : les services ne sont réveillés que par un vrai changement, un lecteur en pause est relu toutes les 30 secondes au lieu de 10, et une application installée dans un sous-dossier se voit aussitôt. Un lecteur qui repart sans prévenir se verrait donc 30 secondes plus tard.

**0.33.2** (sûreté) : pas encore publiée. Une image, un QR code ou un dessin malveillant ne peut plus faire tomber la barre ; une copie trop lourde n'entre plus coupée dans l'historique, et Lucarne le dit une fois. Notes et réglages : lisibles par toi seul sur le disque.
Une phrase commencée revient après avoir changé un rendez-vous ; retirer un agenda demande confirmation sur place ; un jeu réduit ou resté sur un autre bureau ne cache plus la barre ; les raccourcis reviennent si le service de KDE redémarre, sans remplacer ceux que tu as choisis.
Windows, compilé seulement : « Terminer » ferme les fenêtres au lieu de tuer le programme, ce qui sort d'une archive venue d'internet garde l'avertissement de Windows, la mise à jour est vérifiée avant d'être lancée, et la place de la barre revient si l'Explorateur redémarre.

**0.33.1** (au repos, la barre dort) : publiée, installée sur un PC KDE. Sous Linux, trois fois moins de réveils du processeur (14 à 4,6 par seconde) : la lumière de nuit, le réseau et les applications installées préviennent, au lieu d'être relus sans cesse.
Batterie et luminosité d'un portable : toujours relues toutes les quatre secondes. Windows : rien ne change.

**0.33.0** (micro d'un clic, copies à tirer ou par leur chiffre) : publiée, pas encore utilisée au quotidien. Un petit écran montre sept copies au lieu de neuf. Le micro coupé l'est pour toutes les applications ; Discord garde son propre bouton, sans lien avec celui-ci.
Windows : seul le micro par défaut est suivi, et les copies d'images n'y sont pas gardées ; compilé seulement.

**0.32.0** (solidité) : publiée avec la 0.33.0, pas encore utilisée au quotidien. Un fichier de notes illisible n'est plus jamais écrasé : Lucarne le dit, réessaie, et réunit les deux dès qu'il revient ; un disque plein aussi se dit. Devant un plein écran, ni panneau, ni son d'annonce ;
le volume et la fin d'un minuteur restent. Windows : protection contre les partages vérifiée sur la fenêtre par un essai automatique, jamais avec un vrai partage.

**0.31.1** (un direct le reste quand on change d'onglet, reprend d'un seul clic et ne propose plus que ce qui marche) : installée sur un PC KDE. Comportement de Twitch relevé dans un vrai Helium : il refuse de reprendre tant que son onglet est caché, puis repart seul dès qu'on le revoit. Lucarne le dit, et ouvre l'onglet elle-même si l'extension « Plasma Integration » est installée (chemin non essayé). Windows : compilé seulement.

**0.31.0** (Meta+Entrée mène au bon onglet) : essayée avec un vrai Helium, un vrai KWin et l'extension de KDE (`packaging/essai-onglet.sh`), dans une session à part ; jamais avec Firefox. Windows : compilé seulement.

**0.30.2** (les liens vers une image deviennent l'image) : publiée avec la 0.31.0. Essayée sur de vrais sites ; Windows : compilé seulement.

**0.30.1** (animations sans traîne, onglets qui restent sous la souris) : installée sur un PC KDE. Une note quittée rend le clavier, et un panneau du coin ramène toujours au coin.

**0.30.0** (chaque état s'ouvre chez lui) : installée sur un PC KDE. Windows : compilé seulement.

**0.29.1** : publiée avec la 0.30.0. Cinq défauts corrigés : copier un mot-dièse accentué (« #métro ») ne ferme plus Lucarne, un rendez-vous supprimé ou modifié attend le nouveau mot de passe au lieu d'être oublié, un agent ouvert depuis l'encoche est bien marqué lu, la liste des programmes ne reste plus en mémoire, et le menu de l'AppImage ne propose plus d'outils disparus. Vérifiée par des tests ; Windows : compilé seulement.

**0.29.0** (Îlots flottants) : installée sur un PC KDE. Les îlots sont essayés en images (1000 à 1920 pixels de large) et mesurés au repos dans un KWin à part : 0,5 Mo de plus que le style Lucarne, processeur presque nul. Pas encore utilisés au quotidien. Windows : compilé seulement.

**0.28.0** : Barre rendue après un arrêt brutal : essayée pour de vrai. Collage : essayé dans un KWin à part (`scripts/essai-collage.sh`), en AZERTY et en Bépo. Windows : compilé seulement.

- Collage par Entrée : xterm et quelques vieux terminaux n'ont pas de raccourci sûr, Lucarne y copie seulement. Sous Windows, une fenêtre lancée en administrateur refuse ses touches.
- La barre rendue après un arrêt brutal ne l'est pas si la sentinelle (« lucarne-garde ») est tuée aussi, par exemple quand tout le service est arrêté de force : `lucarne restore`, ou relancer Lucarne, la remet.

- Musique et vidéo dans le même navigateur : il n'annonce qu'un seul lecteur, Lucarne ne peut pas les départager. Il faut une application de musique à part (Spotify, Strawberry…).
- « Ouvrir le mail » ouvre la boîte, pas le message précis. Boîtes reconnues : Gmail, iCloud, Outlook, Proton et Yahoo sur le web, Thunderbird, KMail, Geary, Evolution, Outlook. Un code qui n'arrive par
  aucune notification reste inconnu.
- Accords de Claude Code : seulement dans T3 Code. La demande disparaît de Lucarne quand sa fenêtre passe devant ; si tu réponds depuis un autre appareil, elle peut rester jusqu'à la fin de la commande.
  La commande demandée est écrite dans un fichier privé en mémoire (`/run/user`), effacé dès la réponse.

- Import 2FA : essayé avec des images et des exports fabriqués, y compris au format d'Apple ; jamais avec une vraie capture d'iPhone ni un vrai export d'Apple. Une image `.heic` n'est
  pas lue (une capture d'écran d'iPhone est en `.png`). Un QR code très dense ou flou peut ne pas se lire : exporte moins de comptes à la fois. Effacer un fichier
  n'efface pas les copies d'une sauvegarde ou d'un instantané du disque.
- Écran de l'iPhone : jamais essayé avec un vrai iPhone. Une application peut masquer ses codes pendant la recopie. Rien d'équivalent sous Windows.
- Agendas : la connexion à un vrai compte iCloud marche ; l'écriture est essayée contre un vrai serveur local (Radicale). Un rendez-vous qui se répète se supprime d'ici mais se modifie dans son agenda.
  Un changement fait ailleurs met jusqu'à un quart d'heure à arriver. Supprimer un rendez-vous avec des invités peut les prévenir. Les Rappels d'Apple ne passent plus par une voie ouverte : ils ne se lisent pas d'ici.
- SMS et iMessage de l'iPhone : non repris.
- Codes de connexion : la page est reconnue à son titre, seulement quand tu ouvres Alt+Espace. Un site trompeur peut imiter un titre, regarde l'adresse avant de coller. Garde les codes de secours donnés par chaque site : il n'y a pas d'export.
- Partage d'écran : sous Linux, seuls les partages qui passent par PipeWire sont vus (tous ceux de Wayland). Le masque arrive un instant après le début.
- Linux : fenêtres, miniatures et bureaux virtuels demandent KDE. Ailleurs, la barre s'affiche sans eux ; sous GNOME, comme une simple fenêtre X11.
- Menus des applications (Dock) : KDE et Qt surtout ; les autres ne montrent que leur nom, qui ouvre leurs fenêtres. Il faut relancer les applications déjà ouvertes.
- Images glissées depuis Discord : essayées avec un serveur local, pas encore à la souris depuis Discord. Une image privée d'un site où il faut être connecté peut être refusée.
- Îlots flottants : ils remplacent la « Barre unique », et qui l'avait choisie y passe d'office. Les titres des fenêtres se voient au survol, les chiffres du PC dans le Moniteur. L'anneau se met à jour toutes les dix secondes.
- « LIVE » : reconnu à l'adresse (Twitch, Kick…), au lecteur (radio) ou aux mots du titre. Twitch dans un navigateur se reconnaît au titre de sa fenêtre : une fois vu, le direct est retenu même onglet derrière. Si Lucarne démarre alors que l'onglet est déjà caché, elle le reconnaît sous Linux à sa durée sans fin (essayé dans un Helium), pas sous Windows. Un direct que rien n'annonce s'affiche comme un morceau sans durée.
- AppImage : 64 bits, glibc 2.35 au moins (Ubuntu 22.04, Debian 12, Fedora 36 et après).
- Windows : l'ouverture et le setup sont essayés chez GitHub, jamais sur un vrai PC. Il faut OpenGL. Pas de luminosité, ni d'aperçu des fenêtres ; une seule barre, sur l'écran
  principal ; notifications soumises à l'accord de Windows.

**Partis avec la 0.25** : l'explorateur de fichiers, la visionneuse de photos, la calculatrice et le bloc-notes séparés, le Widget Studio, le temps d'écran, la lecture des codes par
e-mail et par webcam, le suivi GitHub, les assistants à clé et le serveur MCP. Les brouillons du bloc-notes sont repris une fois dans les notes de la Journée, et
`~/.local/share/lucarne/notes.json` reste intact.

## Compiler

    cargo build --release
    cargo build --release --target x86_64-pc-windows-msvc    (sous Windows ; compilé avec MinGW, il s'arrête au lancement)
    ./packaging/lecteur.sh && ./packaging/appimage.sh dist

Publier une version : changer `version` dans `Cargo.toml` et fusionner dans `main`. GitHub teste, fabrique l'AppImage et le
setup, puis les publie. Sans nouveau numéro, rien n'est publié.

Plusieurs idées (barre qui sort depuis la souris, îlots qui se penchent vers elle, lumière au clic, recette du verre) viennent de
[Smooth](https://github.com/fursonek/smooth) et de sa variante [Smooth Desktop](https://github.com/laroping/smooth-desktop) ; l'icône active qui s'étire et les
îlots de largeur stable, de [Pilune](https://github.com/JunnDung/pilune). Aucun code n'en est repris.

L'idée du menu des applications dans la barre vient de [Lickintosh](https://github.com/kelian-4/lickintosh), sans code repris.

Lucarne est libre, sous licence [MIT](LICENSE).

Polices : Inter (OFL, modifiée : ses chiffres de largeur fixe servent d'office) et Phosphor (MIT), licences dans `assets/`.
