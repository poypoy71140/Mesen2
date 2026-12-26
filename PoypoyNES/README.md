# Consoles Poypoy

Émulateur de plusieurs consoles pour Windows, écrit en Rust ; suite de PoypoyNES. Le moteur
NES / Famicom est neuf, et sa base de jeux et sa palette viennent de Mesen. Les autres
consoles tournent avec les moteurs libres de jgenesis. Tout est sous licence GPL-3.
Aucun jeu, BIOS, logo ou visuel de constructeur n'est fourni.

| Console | Fichiers | À fournir dans le dossier `BIOS` |
| --- | --- | --- |
| NES, Famicom | `.nes` | |
| Famicom Disk System | `.fds` | `disksys.rom` |
| Master System, Game Gear, SG-1000 | `.sms`, `.gg`, `.sg` | |
| Mega Drive, 32X | `.md`, `.gen`, `.bin`, `.smd`, `.32x` | |
| Mega-CD | `.cue` (avec ses `.bin`), `.chd` | `bios_CD_U.bin`, `bios_CD_E.bin`, `bios_CD_J.bin` selon le pays du jeu |
| Super Nintendo | `.sfc`, `.smc`, `.fig`, `.swc` | seulement pour les jeux à puce DSP ou ST : `dsp1b.rom`, `dsp2.rom`, `dsp3.rom`, `dsp4.rom`, `st010.rom`, `st011.rom`, `st018.rom` |
| Game Boy, Game Boy Color | `.gb`, `.gbc` | |
| Game Boy Advance | `.gba` | rien d'obligatoire ; `gba_bios.bin` est utilisé s'il est là, sinon un BIOS libre |
| PC Engine | `.pce` | |
| PC Engine CD | `.cue`, `.chd` | `syscard3.pce` |

Les jeux en cartouche peuvent rester dans un `.zip` ou un `.7z`. Un CD doit être décompressé.
Les fichiers de `BIOS` sont aussi cherchés près des jeux. Pas encore gérés : Neo Geo et arcade.

## Utilisation

Lancer `ConsolesPoypoy.exe`. Au premier démarrage, les réglages, parties, jaquettes et records
de PoypoyNES sont copiés s'il se trouve dans le même dossier, au-dessus ou à côté ; l'ancien
dossier n'est pas modifié. Le dossier des jeux réglé dans Mesen est repris s'il n'y en a pas
d'autre ; les fichiers de Mesen sont lus mais jamais modifiés.

L'accueil montre d'abord les consoles qui ont des jeux, puis les jaquettes de la console
choisie. « Dossiers de jeux », dans le menu du haut, ajoute ou retire des dossiers ; leurs
sous-dossiers comptent aussi. Les jeux de toutes les consoles peuvent être mélangés.

Favoris : Y sur la manette (le bouton de gauche du losange), Select tenu une seconde, ou F2 au
clavier ajoute ou retire le jeu choisi. Ils sont gardés dans `Favoris.txt`.

| Action | Clavier (positions) | Manette |
| --- | --- | --- |
| Croix | flèches | croix ou stick |
| A / B | X / W (Z en qwerty) | A / B |
| Mega Drive : A B C, X Y Z | W X C, Q S D | Y B A, L X R |
| Super Nintendo : A B X Y L R | X W S Q A Z | mêmes noms |
| Game Boy Advance : L R | Q S | L R |
| Start / Select | Entrée / Retour arrière ou Maj droite | Start / Select |
| Menu du jeu, puis accueil | Échap | Home ou Select + Start |
| Fermer l'application | bouton « Quitter » en haut à droite de l'accueil, ou dernière ligne du menu du jeu | idem |
| Signaler un défaut | F8 | menu du jeu |
| Plein écran | F11 ou Alt + Entrée | menu Options |
| Mesures | F3 | menu du jeu |
| Enregistrer / charger (case 1) | F5 / F7 | menu du jeu |
| Avance rapide | Tab maintenu | |

Devant les jaquettes : gauche et droite choisissent un jeu, A le lance, bas ouvre les parties
gardées, B revient aux consoles, haut ouvre le menu. La dernière partie est toujours gardée en quittant.

## Affichage

Filtre CRT, 4:3, 4:3 avec le menu du jeu sur les côtés (Zelda 1, Super Mario Bros. et
Super Mario Bros. 3), ou pixels carrés. Les panneaux relisent la mémoire du jeu en
cours : aucun dessin de jeu n'est fourni avec l'application.

Jaquettes : une image du même nom que le jeu dans `Jaquettes/`
(`Jaquettes/Mega Drive/` et ainsi de suite pour les autres consoles), sinon celles déjà
présentes dans Mesen, sinon celles de libretro-thumbnails (téléchargement que les
options permettent de couper ; seul le nom du jeu est demandé au site).

## Manettes et multitap

L'écran « Manettes » montre jusqu'à quatre manettes et allume les boutons appuyés. Un
appui court essaie un bouton, un appui d'une seconde agit : Select change le joueur,
Start règle le rôle de chaque touche (L, R, L2, R2, sticks et leurs clics compris), gauche choisit ceux qui sautent (A) et
courent (B), droite change l'image, A change le multitap, B revient.

Multitap automatique (d'après la base de jeux), NES Four Score ou adaptateur Famicom.
Sans multitap, les manettes 3 et 4 jouent avec les joueurs 1 et 2. Le multitap n'existe que
pour la NES : deux joueurs au plus sur les autres consoles.

Les touches se règlent séparément pour les consoles à deux boutons, la Mega Drive, la Super
Nintendo et la Game Boy Advance : l'écran règle celles de la console choisie sur l'accueil.

Quand 1 Up Controllers (ou un logiciel semblable) crée une copie Xbox 360 virtuelle de
la manette, la copie est ignorée. Si elle appuie seule, elle redevient un joueur.

## Speedrun

NES seulement. Super Mario Bros. (et ses variantes) : chrono, temps par niveau et record, gardé dans
`Speedrun/`.

## Journal

`Journal/journal.txt` note le PC, l'écran, le son, le jeu, les manettes, une mesure de
vitesse par minute, chaque à-coup et chaque erreur ; `journal-precedent.txt` est celui
du lancement d'avant. « Signaler un défaut » ajoute un `Defaut ….zip` : image, dix
dernières secondes de son et de boutons, et la partie en cours. Tout reste sur le PC.

## Vitesse et son

La région vient, dans l'ordre : du choix du joueur, de la base de jeux, du contenu
du jeu, de l'en-tête, puis du nom du fichier. Elle fixe à la fois la vitesse
(60,0988 ou 50,007 images par seconde pour la NES) et le son. L'écran n'y change rien.

En plein écran, l'écran passe à 120 Hz pour un jeu américain ou japonais et à 100 Hz pour un
jeu européen, s'il le propose, pour un défilement régulier. Un écran sans 100 Hz reste à
120 Hz : plus bas, les commandes sembleraient en retard. La fréquence habituelle revient en
quittant le jeu. Ce réglage se coupe dans Options, « Écran à 120 ou 100 Hz selon le jeu ».

Une fréquence créée dans le panneau de la carte graphique est essayée même si Windows ne la
montre pas ; il faut alors confirmer l'image avec A, sinon l'ancienne revient après 15 secondes.
Couper puis remettre l'option repose la question.

Sous Windows, l'affichage passe par Direct3D 11, qui ne garde qu'une image en attente. En cas
de problème d'image, la ligne `rendu=direct3d` dans `consoles-poypoy.ini` revient à Direct3D 9.

## Traductions et hacks (patchs)

Un patch `.ips` ou `.bps` posé à côté du jeu, avec le même nom (`Jeu (USA).nes` et
`Jeu (USA).ips`), est appliqué au lancement. On peut aussi choisir le jeu sur l'accueil puis
glisser le patch sur la fenêtre : il est copié sous le bon nom. Le fichier du jeu n'est jamais
modifié, la vitesse reste celle du jeu d'origine et les sauvegardes sont séparées. Enlever le
patch du dossier redonne le jeu d'origine.

Le format BPS vérifie qu'il s'agit de la bonne version du jeu. Le format IPS n'en dit rien :
Consoles Poypoy refuse seulement ceux qui empêcheraient clairement le jeu de démarrer.

## Limites connues

NES : les circuits de cartouche gérés sont listés dans `core/src/mappers/mod.rs`. Pas encore
gérés : Vs. System, son FM de la VRC7, NSF, UNIF, une partie des cartouches pirates et des
accessoires.

Autres consoles : la vitesse vient du nom du fichier, sinon de l'en-tête du jeu ; la changer
demande de redémarrer le jeu. Pas de pistolet, de souris ni de multitap. Les jeux de Mega-CD et
de PC Engine CD n'ont pas pu être essayés, faute de BIOS.

## Construire

    cargo test --release
    cargo build --release -p consoles-poypoy --target x86_64-pc-windows-gnu

`nes-test` (paquet `nes-core`) fait tourner le moteur sans fenêtre : ROM de test,
captures, mesure de vitesse.

`--features essai` ajoute de fausses manettes (voir `app/src/fake_pads.rs`).

## Crédits

- Base de jeux et palette NES : Mesen (GPL-3).
- Moteurs des autres consoles : jgenesis, de jsgroth (GPL-3), <https://github.com/jsgroth/jgenesis>.
- BIOS libre de Game Boy Advance : DenSinH et fleroviux (MIT, `consoles/assets`).
- Couleurs des écrans de Game Boy Color et Advance : libretro/common-shaders (domaine public).
- Police Press Start 2P, CodeMan38 (SIL Open Font License, `app/assets/PressStart2P-OFL.txt`).
- Images des manettes, reprises de 1 Up Controllers, d'après Wikimedia Commons :
  Evan-Amos (domaine public) et Chris Woodrich (DualSense, CC BY-SA 4.0, recadrée ;
  <https://creativecommons.org/licenses/by-sa/4.0/deed.fr>).
