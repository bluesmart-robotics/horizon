# WinCraft pour Horizon

Tes fenêtres (MATLAB, navigateur, Discord, éditeur de code...) affichées en direct sur des écrans
accrochés dans le monde, **et pilotables depuis le jeu** : clic, molette, survol et clavier.
C'est une réécriture native Rust de l'idée du mod Fabric WinCraft Desktop, pour Horizon. Le jeu
garde le focus : les clics et les touches sont envoyés à la fenêtre par messages Windows, sans
la mettre au premier plan ni bouger ta vraie souris.

## Placer un écran

Vise la face d'un bloc (mur, sol ou plafond), puis :

```
/wincraft windows                    les fenêtres visibles, avec leur titre
/wincraft place 1 4 MATLAB           écran 1, 4 blocs de large : la fenêtre « MATLAB... »
/wincraft place 2 3 Figure 1         écran 2 : la figure 1
/wincraft place 3 8 monitor 1        écran 3 : tout l'écran 1
/wincraft source 1 Chrome  ·  /wincraft size 1 6  ·  /wincraft remove 1  ·  /wincraft list
/wincraft fps 30                     images par seconde de capture (15 par défaut)
/wincraft sensitivity 1.5            vitesse du pointeur en mode contrôle (1 par défaut)
```

La source est un morceau du titre de la fenêtre (majuscules ignorées ; la plus grande gagne).
4 écrans au maximum, enregistrés par monde ou par serveur. Le mod est côté client.

## Interagir

- **Viser un écran** (jusqu'à 32 blocs) : un pointeur s'affiche sur l'image là où tu vises,
  et la fenêtre le voit passer (survol, infobulles).
  - **Clic gauche / clic droit** : cliquent dans la fenêtre à cet endroit, au lieu de casser ou
    d'utiliser. Maintenir le clic permet de glisser.
  - **Molette** : fait défiler la fenêtre au lieu de changer d'objet en main.
- **Clic molette sur un écran : mode contrôle.** Le joueur ne bouge plus, la souris déplace le
  pointeur sur la fenêtre, ses boutons et sa molette y cliquent, et **le clavier tape dans la
  fenêtre** (texte, Entrée, Retour arrière, flèches, Tab, F1 à F12, Ctrl+A/C/V/X/Z). Le monde
  reste visible, sans voile sombre.
- **Échap** quitte le mode contrôle et rend la souris et le clavier au jeu.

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
- Les écrans se placent par commande, pas en posant un bloc.
