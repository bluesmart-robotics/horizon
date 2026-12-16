# RSim — Résultats de la Phase 3 (visualisation dans Horizon)

Date : 2026-12-16. Référence : [GUIDE-CONVERSION.md](GUIDE-CONVERSION.md), § 8, Phase 3.
Code : `C:\Users\LENOVO\dev\rsim` (module `bridge`, option `--horizon`, script `tools\horizon-demo.ps1`).

## 1. Résumé

| | Résultat |
| --- | --- |
| Drones affichés | 4, chacun fait de 7 entités `block_display` : corps à la couleur du drone (noir, bleu, vert, violet), deux bras en X, rotors avant orange et arrière gris |
| Mouvement | position et attitude (roulis, tangage, lacet) suivies, interpolées par le jeu sur 2 ticks |
| Cadence | **19 à 20 images par seconde**, soit une par tick du jeu ; le jeu affiche 20 à 21 images/s sur le portable |
| Coût de RSim | ~1 % d'un cœur, 11 Mo |
| Code d'Horizon modifié | aucun : socket de contrôle + datapack |
| Reprise | le pont se reconnecte seul si le jeu est fermé puis relancé |

**Acceptation** : atteinte. Les 4 drones bougent dans le jeu en suivant rsim-core, à la cadence du jeu. Le vol a été vérifié par des captures d'écran en cours de démo (décollage depuis la plage, carré à 8 m, cercle, atterrissage), pas à l'œil en direct.

## 2. Comment ça marche

```
 rsim-core ──(socket de contrôle, 1 commande par tick)──▶ Horizon
   poses des 4 drones                                    stockage rsim:frame
   → 28 pièces : position, translation,                    → fonction rsim:tick (datapack)
     rotation, échelle                                       → tp + data merge de chaque block_display
```

- **Socket de contrôle** : le fichier `ctl.json` (ou `%TEMP%\horizon-control.json`) donne un port local et un jeton. RSim s'authentifie (`auth JETON`), puis envoie des lignes `command …`.
- **Une commande par tick** : la socket n'exécute qu'une commande par tick (mesuré : 20 par seconde, même en rafale). Commander chaque pièce séparément donnerait 1 à 2 images par seconde pour 4 drones. RSim envoie donc, à chaque tick, une seule commande qui dépose les 28 poses dans le stockage `rsim:frame`. Le datapack les applique au même tick.
- **Une image d'avance** : RSim envoie la pose suivante avant d'avoir reçu la réponse à la précédente. Sans cela, on tombe à 10 images par seconde.
- **Datapack `rsim`** (installé par `--horizon-world`) : `#minecraft:tick` → `rsim:tick`, parcours de liste, fonctions macro `rsim:spawn` et `rsim:pose`. Il n'utilise que des commandes de Minecraft Java ; le même pont marcherait avec un Minecraft vanilla.
- **Pièces** : chaque `block_display` a sa rotation (`left_rotation` = attitude du drone × lacet propre de la pièce), son échelle et sa translation. La translation est recalculée à chaque image pour que la pièce reste à sa place sur le drone.
- **Repères** : NED → jeu : (x, y, z)jeu = O + (est, −bas, −nord), avec O l'origine NED. C'est le même O que pour les collisions (`--world` sur une copie du même monde, ou `--origin`).
- **Discrétion** : RSim coupe `send_command_feedback`, sinon le chat affiche une ligne par image.

## 3. Ce qui a été vérifié

| Vérification | Résultat |
| --- | --- |
| Tests Rust du pont (repères, attitude, quaternions, commandes et datapack cohérents) | 3 tests, 64 au total, clippy sans avertissement |
| Débit de la socket | 20 commandes/s séquentiel ou en rafale ; `tp` et `data merge` sur `block_display` acceptés |
| Affichage au sol | 4 drones posés sur la plage, couleurs et orientation justes (rotors orange vers le nord) |
| Vol (démo `demo_horizon.py`) | décollage, montée à 8 m, carré de 10 m, cercle avec lacet, atterrissage, visibles en captures |
| Collisions visibles | premier essai : départs sous des chênes ; les drones s'arrêtent dans le feuillage (`oak_leaves` signalé) |
| Cadence | 19,0 à 19,7 images/s envoyées ; jeu à 20 ticks/s et 20 à 21 images/s |

## 4. Points à savoir

- **10 images/s quand personne ne touche le clavier** : Minecraft (et Horizon) réduit l'affichage à 10 images/s au bout d'une minute d'inactivité (`inactivityFpsLimit: afk`). Le script de démo passe ce réglage à `minimized` dans le dossier de jeu de test.
- **Jeu en pause** : si le jeu est en pause (perte du focus avec `pauseOnLostFocus`), le pont attend et les drones restent figés jusqu'à la reprise.
- **Entités restantes** : à l'arrêt de RSim, les drones restent affichés, immobiles. Ils sont supprimés au lancement suivant (`kill @e[tag=rsim]`).
- **Ton propre monde** : pour l'utiliser dans ton instance, active « Agent Control » (Horizon > Settings > AI Agent) et lance `rsim --horizon auto --horizon-world <dossier du monde>`. Le datapack sera ajouté au dossier `datapacks` de ce monde. Les essais ont été faits sur la copie `rsim-ref\horizon-home\saves\rsim-test`, avec un dossier de jeu séparé.
- **Version de jeu** : la version Nightly installée ne connaît pas encore la commande `camera pose` (caméra sans joueur) de la doc du fork. Les captures ont été prises en déplaçant le joueur (sur des plateformes de verre posées dans le monde de test).

## 5. Choix et suite

- **D-13** : pont par socket de contrôle et datapack, plutôt qu'un mod natif. Il ne touche pas au code d'Horizon, survit aux mises à jour du jeu et marche avec Minecraft vanilla. La seule limite est le rythme d'une commande par tick, qui correspond déjà à la cadence du jeu.
- Le mod natif `horizon-rsim` reste utile pour la **Phase 4** : les caméras ont besoin du rendu hors écran (`horizon-mod-render`), que la socket ne donne pas. On y passera l'échange de poses si une cadence supérieure à 20 Hz devient nécessaire.
