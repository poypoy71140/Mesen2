# PoypoyNES (prototype)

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
| Menu du jeu | Échap | Home ou Select + Start |
| Plein écran | F11 | |
| Mesures | F3 | |
| Enregistrer / charger (emplacement 1) | F5 / F7 | |
| Avance rapide | Tab maintenu | |

## Vitesse et son

La région vient, dans l'ordre : du choix du joueur, de la base de jeux, du contenu
du jeu, de l'en-tête, puis du nom du fichier. Elle fixe à la fois la vitesse
(60,0988 ou 50,007 images par seconde) et le son. L'écran n'y change rien.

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
