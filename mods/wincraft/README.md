# WinCraft pour Horizon

Tes fenêtres (MATLAB, navigateur, Discord, éditeur de code...) affichées en direct sur des blocs
écran posés dans le monde, **et pilotables depuis le jeu** : clic, molette, survol et clavier.
C'est une réécriture native Rust de l'idée du mod Fabric WinCraft Desktop, pour Horizon. Le jeu
garde le focus : les clics et les touches sont envoyés à la fenêtre par messages Windows, sans
la mettre au premier plan ni bouger ta vraie souris.

## Poser un écran

Les écrans sont des blocs : **Écran WinCraft** (`wincraft:ecran`), dans l'onglet créatif
WinCraft, ou en survie : 8 vitres + 1 redstone au centre donnent 8 écrans.

- **Pose-les côte à côte** : des blocs qui regardent du même côté, dans le même plan, forment un
  seul écran (le plus grand rectangle qu'ils remplissent). Un bloc se tourne vers toi quand tu le
  poses ; posé contre le côté d'un écran, il prend son orientation, ce qui agrandit le mur.
  Murs, sols et plafonds marchent.
- **Casse un bloc** (Maj + clic gauche, à la pioche pour le récupérer) : l'écran rétrécit, ou
  disparaît avec son dernier bloc.
- **Clic droit sur un écran vide** (ou **Maj + clic droit** sur n'importe quel écran) : un menu
  liste les fenêtres visibles et les écrans du PC. Un champ en haut prend un morceau de titre
  (« MATLAB », « Figure 1 »...) si la fenêtre voulue n'est pas dans la liste. « Vider l'écran »
  l'éteint.
- L'image garde ses proportions, centrée dans le rectangle de blocs.

Le choix de chaque écran est enregistré par monde ou par serveur, bloc par bloc. Les 4 écrans
les plus proches qui affichent quelque chose sont en direct.

```
/wincraft windows                    les fenêtres visibles, avec leur titre
/wincraft source Figure 1            l'écran visé affiche la fenêtre « Figure 1... »
/wincraft source monitor 2           l'écran visé affiche tout l'écran 2
/wincraft clear  ·  /wincraft list
/wincraft fps 30                     images par seconde de capture (15 par défaut)
/wincraft sensitivity 1.5            vitesse du pointeur en mode contrôle (1 par défaut)
```

## Interagir

- **Viser un écran** (jusqu'à 32 blocs) : un pointeur s'affiche sur l'image là où tu vises,
  et la fenêtre le voit passer (survol, infobulles).
  - **Clic gauche / clic droit** : cliquent dans la fenêtre à cet endroit, au lieu de casser ou
    d'utiliser. Maintenir le clic permet de glisser.
  - **Molette** : fait défiler la fenêtre au lieu de changer d'objet en main.
  - **Maj** enfoncée : l'écran redevient un bloc ordinaire (casser, poser contre lui).
- **Clic molette sur un écran : mode contrôle.** Le joueur ne bouge plus, la souris déplace le
  pointeur sur la fenêtre, ses boutons et sa molette y cliquent, et **le clavier tape dans la
  fenêtre** (texte, Entrée, Retour arrière, flèches, Tab, F1 à F12, Ctrl+A/C/V/X/Z). Le monde
  reste visible, sans voile sombre.
- **Échap** quitte le mode contrôle (ou le menu) et rend la souris et le clavier au jeu.

## Compiler et lancer

Comme MonoView : pas besoin de recompiler Horizon. Le launcher compile seulement le mod contre
le SDK de ta version d'Horizon (release ou Nightly officielle).

```sh
cd mods/wincraft
cargo horizon-mod update                 # cale le mod sur la dernière build qui a un SDK signé
horizon-launcher native-lock .           # fige xcap et windows-sys dans Cargo.lock
cargo horizon-mod build                  # produit target/horizon-mod/wincraft.hmod
```

Puis page **Mods** du launcher → ajouter le dossier ou le `.hmod` → **Build**.

## Limites

- **Windows uniquement pour l'interaction.** L'affichage marche aussi sous Linux et macOS, mais
  les clics et les touches n'y sont pas envoyés.
- Les messages envoyés à une fenêtre en arrière-plan marchent bien avec les applis Windows
  classiques. Certaines applis basées sur Chromium ou Electron (Discord, VS Code, navigateurs,
  figures MATLAB `uifigure`) ignorent parfois une partie de ces clics ou touches. C'est la limite
  du « sans voler le focus ».
- Les raccourcis qui lisent l'état réel des touches (Maj+flèches pour sélectionner, Alt+...)
  ne passent pas : seuls Ctrl+lettre (copier, coller...) sont traduits.
- Un écran derrière un mur lointain (au-delà de la portée de visée des blocs, environ 5 blocs)
  peut encore être visé à travers ce mur.
- Le bloc fait du mod un mod **client + serveur** : il marche en solo et sur un serveur Horizon
  qui a le mod. Un serveur vanilla, ou sans le mod, refuse la connexion.
