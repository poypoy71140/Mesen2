# PoypoyNES (prototype 2)

Émulateur NES / Famicom pour Windows, écrit en Rust. Le moteur est neuf ; la base
de jeux et la palette de couleurs viennent de Mesen, d'où la même licence (GPL-3).
Aucun jeu, BIOS ou visuel de Nintendo n'est fourni.

## Utilisation

Lancer `PoypoyNES.exe`. Au premier démarrage, le dossier des jeux réglé dans Mesen
est repris automatiquement ; les fichiers de Mesen sont lus mais jamais modifiés.

| Action | Clavier (positions) | Manette |
| --- | --- | --- |
| Croix | flèches | croix ou stick |
| A / B | X / W (Z en qwerty) | A / B |
| Start / Select | Entrée / Retour arrière ou Maj droite | Start / Select |
| Menu du jeu, puis accueil | Échap | Home ou Select + Start |
| Fermer l'application | bouton « Quitter » en haut à droite de l'accueil, ou dernière ligne du menu du jeu | idem |
| Signaler un défaut | F8 | menu du jeu |
| Plein écran | F11 ou Alt + Entrée | menu Options |
| Mesures | F3 | menu du jeu |
| Enregistrer / charger (case 1) | F5 / F7 | menu du jeu |
| Avance rapide | Tab maintenu | |

Sur l'accueil : gauche et droite choisissent un jeu, A le lance, bas ouvre les parties
gardées, haut ouvre le menu. La dernière partie est toujours gardée en quittant.

## Affichage

Filtre CRT, 4:3, 4:3 avec le menu du jeu sur les côtés (Zelda 1, Super Mario Bros. et
Super Mario Bros. 3), ou pixels carrés. Les panneaux relisent la mémoire du jeu en
cours : aucun dessin de jeu n'est fourni avec l'application.

Jaquettes : une image du même nom que le jeu dans `Jaquettes/`, sinon celles déjà
présentes dans Mesen, sinon celles de libretro-thumbnails (téléchargement que les
options permettent de couper ; seul le nom du jeu est demandé au site).

## Manettes et multitap

L'écran « Manettes » montre jusqu'à quatre manettes et allume les boutons appuyés. Un
appui court essaie un bouton, un appui d'une seconde agit : Select change le joueur,
Start règle le rôle de chaque touche (L, R, L2, R2, sticks et leurs clics compris), gauche choisit ceux qui sautent (A) et
courent (B), droite change l'image, A change le multitap, B revient.

Multitap automatique (d'après la base de jeux), NES Four Score ou adaptateur Famicom.
Sans multitap, les manettes 3 et 4 jouent avec les joueurs 1 et 2.

Quand 1 Up Controllers (ou un logiciel semblable) crée une copie Xbox 360 virtuelle de
la manette, la copie est ignorée. Si elle appuie seule, elle redevient un joueur.

## Speedrun

Super Mario Bros. (et ses variantes) : chrono, temps par niveau et record, gardé dans
`Speedrun/`.

## Journal

`Journal/journal.txt` note le PC, l'écran, le son, le jeu, les manettes, une mesure de
vitesse par minute, chaque à-coup et chaque erreur ; `journal-precedent.txt` est celui
du lancement d'avant. « Signaler un défaut » ajoute un `Defaut ….zip` : image, dix
dernières secondes de son et de boutons, et la partie en cours. Tout reste sur le PC.

## Vitesse et son

La région vient, dans l'ordre : du choix du joueur, de la base de jeux, du contenu
du jeu, de l'en-tête, puis du nom du fichier. Elle fixe à la fois la vitesse
(60,0988 ou 50,007 images par seconde) et le son. L'écran n'y change rien.

En plein écran, l'écran passe à 120 Hz pour un jeu américain ou japonais et à 100 Hz pour un
jeu européen, s'il le propose, pour un défilement régulier. Un écran sans 100 Hz reste à
120 Hz : plus bas, les commandes sembleraient en retard. La fréquence habituelle revient en
quittant le jeu. Ce réglage se coupe dans Options, « Écran à 120 ou 100 Hz selon le jeu ».

Une fréquence créée dans le panneau de la carte graphique est essayée même si Windows ne la
montre pas ; il faut alors confirmer l'image avec A, sinon l'ancienne revient après 15 secondes.
Couper puis remettre l'option repose la question.

Sous Windows, l'affichage passe par Direct3D 11, qui ne garde qu'une image en attente. En cas
de problème d'image, la ligne `rendu=direct3d` dans `poypoynes.ini` revient à Direct3D 9.

## Traductions et hacks (patchs)

Un patch `.ips` ou `.bps` posé à côté du jeu, avec le même nom (`Jeu (USA).nes` et
`Jeu (USA).ips`), est appliqué au lancement. On peut aussi choisir le jeu sur l'accueil puis
glisser le patch sur la fenêtre : il est copié sous le bon nom. Le fichier du jeu n'est jamais
modifié, la vitesse reste celle du jeu d'origine et les sauvegardes sont séparées. Enlever le
patch du dossier redonne le jeu d'origine.

Le format BPS vérifie qu'il s'agit de la bonne version du jeu. Le format IPS n'en dit rien :
PoypoyNES refuse seulement ceux qui empêcheraient clairement le jeu de démarrer.

## Formats

`.nes`, `.fds`, `.zip`, `.7z`, avec correctif `.ips` ou `.bps` du même nom. Les
circuits de cartouche gérés sont listés dans `core/src/mappers/mod.rs`. Pas encore
gérés : Vs. System, son FM de la VRC7, NSF, UNIF, une partie des cartouches pirates
et des accessoires.

## Construire

    cargo test --release
    cargo build --release -p poypoynes --target x86_64-pc-windows-gnu

`nes-test` (paquet `nes-core`) fait tourner le moteur sans fenêtre : ROM de test,
captures, mesure de vitesse.

`--features essai` ajoute de fausses manettes (voir `app/src/fake_pads.rs`).

## Crédits

- Base de jeux et palette : Mesen (GPL-3).
- Police Press Start 2P, CodeMan38 (SIL Open Font License, `app/assets/PressStart2P-OFL.txt`).
- Images des manettes, reprises de 1 Up Controllers, d'après Wikimedia Commons :
  Evan-Amos (domaine public) et Chris Woodrich (DualSense, CC BY-SA 4.0, recadrée ;
  <https://creativecommons.org/licenses/by-sa/4.0/deed.fr>).
