# MonoView pour Horizon

Affiche en direct une fenêtre de ton PC (MATLAB, une figure MATLAB, un navigateur, n'importe quelle
appli) ou un écran entier sur un panneau accroché dans le monde. C'est une réécriture native Rust de
l'idée du mod Java MonoView : pas de Java, pas de Fabric, c'est un mod natif Horizon.

## Utilisation

Vise la face d'un bloc (mur, sol ou plafond), puis tape dans le chat :

```
/monoview windows                      les fenêtres visibles, avec leur titre
/monoview place 1 4 Figure 1           écran n°1, 4 blocs de large, sur la face visée
/monoview place 2 6 MATLAB R2026a      écran n°2 : la fenêtre principale de MATLAB
/monoview place 3 8 monitor 1          écran n°3 : tout l'écran 1
/monoview source 1 Figure 2            changer ce qu'affiche l'écran 1
/monoview size 1 5                     changer sa largeur (la hauteur suit la fenêtre)
/monoview remove 1                     l'enlever
/monoview list                         l'état des 4 écrans
/monoview fps 30                       images par seconde de capture (1 à 60, 15 par défaut)
```

- La source est **un morceau du titre de la fenêtre**, sans tenir compte des majuscules. Si
  plusieurs fenêtres correspondent, la plus grande gagne. Une figure MATLAB s'appelle « Figure 1 »,
  « Figure 2 »..., ou le `Name` que tu lui donnes : `figure('Name','Vitesse')`, puis
  `/monoview place 1 4 Vitesse`.
- La fenêtre doit être **ouverte et non réduite** (elle peut être derrière le jeu). Si elle
  disparaît, l'écran affiche « pas de signal » et la retrouve tout seul dès qu'elle revient.
- 4 écrans au maximum. L'image est réduite à 1280 × 800 au plus, en gardant ses proportions.
- Les écrans sont enregistrés par monde (ou par serveur), dans
  `horizon-mod-data/monoview/` du dossier de jeu.
- Le mod est **côté client** : rien n'est envoyé au serveur, les autres joueurs ne voient pas tes écrans.

## Compiler et lancer

Avec l'outil de mod d'Horizon (`cargo install --locked --path crates/cargo-horizon-mod` depuis le
dépôt Horizon) :

```sh
cd mods/monoview
cargo horizon-mod update                 # cale le mod sur la dernière build qui a un SDK signé
horizon-launcher native-lock .           # fige la dépendance de capture (xcap) dans Cargo.lock
cargo horizon-mod build                  # produit target/horizon-mod/monoview.hmod
cargo horizon-mod run -- --resources <dossier des ressources préparées>
```

Pour l'installer dans ton launcher, donne-lui le `.hmod` (ou le dossier du mod) comme pour tout mod
natif. Le launcher affiche les dépendances qu'il va compiler (xcap) et te demande ton accord.

## Comment ça marche

- **Capture** : un thread par écran récupère la fenêtre avec la crate `xcap` (Windows Graphics
  Capture sous Windows, X11 ou Wayland sous Linux, ScreenCaptureKit sous macOS), la
  réduit si besoin et garde la dernière image.
- **Affichage** : chaque écran est un pipeline de rendu du mod (`assets/monoview/shaders/pipeline/screen.wgsl`).
  L'image est écrite dans le buffer du pipeline (`write_pipeline_buffer`) uniquement quand elle
  change, et le shader lit les pixels dans ce buffer pour peindre le quad placé dans le monde.
- Le dos du panneau est noir et l'image respecte la profondeur (les blocs devant la cachent).

## Limites actuelles

- Les écrans se placent par commande (sur la face visée), pas encore avec un bloc qu'on pose
  comme dans le MonoView Java.
- Pas d'interaction souris/clavier avec la fenêtre affichée (c'est un miroir, comme MonoView).
- Sous Windows 10, la capture Windows Graphics Capture peut entourer la fenêtre capturée d'un
  liseré jaune (c'est Windows qui le dessine, pas le mod). Windows 11 ne le fait plus.
