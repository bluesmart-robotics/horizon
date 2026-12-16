# Desk Panel (prototype)

Une fenêtre Windows affichée en direct sur un panneau dans le monde, pour Horizon.
Mod natif Rust original : il reprend l'idée des « bureaux dans le jeu », pas le code d'un
autre mod. Écrit à partir de la documentation de l'API de mods d'Horizon et de celle des
fonctions Windows utilisées.

## Ce que fait ce prototype

- `/deskpanel show <morceau du titre d'une fenêtre>` : un panneau de 4 blocs de large
  apparaît 3 blocs devant vous et montre cette fenêtre, rafraîchie environ 20 fois par seconde.
- `/deskpanel list` : les fenêtres disponibles. `/deskpanel status` : pourquoi rien ne
  s'affiche. `/deskpanel hide` : retire le panneau.
- Le panneau est caché par les blocs qui sont devant lui, et visible des deux côtés.

Pas encore : clics, clavier, molette, plusieurs panneaux, déplacement du panneau, lanceur
d'applications, son.

## Comment c'est fait

| Fichier | Rôle |
| --- | --- |
| `src/capture.rs` | Windows seulement. Demande à la fenêtre de se peindre dans un bitmap (`PrintWindow`, y compris les fenêtres dessinées par le GPU ou recouvertes) et lit ses pixels. |
| `src/worker.rs` | Le thread de capture : cherche la fenêtre par son titre, publie une image toutes les 50 ms. |
| `src/shared.rs` | L'état partagé entre le jeu, le thread de capture et le rendu : des données simples. |
| `src/panel.rs` | La géométrie du panneau. |
| `src/lib.rs` | Les commandes. |
| `src/mixins/world_drawn.rs` | Le dessin : une fonction compilée dans le crate de rendu du jeu (`[[native.mixin]]` sur `mod_render::render::world_drawn`), qui envoie l'image dans une texture et dessine le quad avec son propre pipeline wgpu. |
| `src/mixins/render_needs.rs` | Demande à la frame de garder la profondeur du monde tant qu'un panneau est affiché. |

La capture passe par la mémoire (une copie par image). L'étape suivante pour la fluidité est
Windows Graphics Capture avec une texture partagée avec le GPU du jeu : seul `capture.rs` et
l'envoi de texture de `world_drawn.rs` changent.

## Ce qui a été vérifié, et ce qui ne l'a pas été

Vérifié (sous Linux, sans Windows ni carte graphique) :

- la géométrie, l'état partagé et les commandes : tests unitaires (`cargo test`) ;
- le code des hooks compile contre la vraie API de mods du dépôt ;
- `capture.rs` compile contre `windows-sys` 0.61 (types et signatures), sans être exécuté ;
- le dessin : `checks/helperrun.rs` exécute `world_drawn.rs` tel quel sur un vrai périphérique
  wgpu (rendu logiciel llvmpipe), relit l'image et vérifie l'orientation, les couleurs sur
  trois formats de cible, le remplacement d'image et le masquage par la profondeur.

Jamais essayé :

- la construction par `cargo horizon-mod` (SDK, outil de mixins) ;
- la capture réelle sous Windows ;
- le rendu dans le jeu. Points à regarder en premier : la hauteur du panneau (il est centré sur
  `Camera::position`, supposée être l'œil), les couleurs avec le HDR activé, et si l'outil de
  mixins accepte la `struct` déclarée dans le corps de la fonction de `world_drawn.rs`.

## Construire (sur un PC Windows)

1. Installer l'outil : depuis la racine du dépôt Horizon,
   `cargo install --locked --path crates/cargo-horizon-mod`.
2. Copier ce dossier **hors** du dépôt Horizon (l'outil le demande).
3. Les trois valeurs de `[native]` dans `horizon-mod.toml` sont des valeurs factices :
   `cargo horizon-mod update` écrit les vraies (le build Horizon visé doit avoir un SDK).
4. Le mod dépend de `windows-sys` : générer son verrou avec
   `horizon-launcher native-lock chemin/vers/deskpanel`.
5. `cargo horizon-mod build`, puis `cargo horizon-mod run -- --resources <ressources préparées>`.

## Refaire la vérification du dessin

`checks/helperrun.rs` se lance comme exemple de `crates/horizon-mod-render` : le copier dans
`crates/horizon-mod-render/examples/`, ajouter temporairement à son `Cargo.toml`

```toml
[dev-dependencies]
deskpanel = { path = "<une copie de ce dossier dont horizon-mod-api pointe vers crates/horizon-mod-api>" }
pollster = "0.4"
```

puis `cargo run -p horizon-mod-render --example helperrun` (il faut un pilote Vulkan ; sous
Linux sans carte graphique, `mesa-vulkan-drivers`). Ne pas committer ces deux changements.
