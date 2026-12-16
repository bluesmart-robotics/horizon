# RSim — Résultats de la Phase 2 (monde voxel)

Date : 2026-12-16. Référence : [GUIDE-CONVERSION.md](GUIDE-CONVERSION.md), § 8, Phase 2.
Code : `C:\Users\LENOVO\dev\rsim` (dépôt git local).

## 1. Résumé

| | Phase 1 | Phase 2 |
| --- | --- | --- |
| Monde | sol plat à z = 0 | sol plat, scène de boîtes, ou **monde Minecraft / Horizon réel** |
| Collisions | sol seulement | blocs (axe par axe) et drone contre drone, signalées dans `simGetCollisionInfo` |
| Capteurs | IMU, baromètre, GPS, magnétomètre | + **télémètres** (`getDistanceSensorData`) et **lidar** (`getLidarData`) |
| Autres méthodes | — | `simTestLineOfSightToPoint`, `simTestLineOfSightBetweenPoints`, `simGetWorldExtents` |
| Formes des blocs | — | **modèle 3D de chaque état de bloc** (jeu de base et mods), voir § 3 bis |
| Tests Rust | 29 | **61** (Linux et Windows), clippy sans avertissement |
| Compilation (portable) | 34 s | 18,8 s (incrémentale) |

**Acceptation** : atteinte.

- Un drone poussé contre un mur s'arrête, et la collision est signalée avec le nom du bloc et la normale. C'est vérifié par un test et dans le monde réel : le drone heurte `minecraft:oak_leaves` à 2,7 m, normale (−1, 0, 0).
- Un lidar de test retrouve la géométrie connue d'une scène de boîtes : chaque point tombe sur le sol, le mur ou le cube, au centimètre près.

## 2. Ce qui a été construit

- **`nbt` / `anvil`** : lecteur des sauvegardes Minecraft Java 1.18+ et Horizon (`level.dat`, régions `.mca`, sections compressées zlib, palettes et longs compactés).
  - Il reconnaît les trois formes de palette rencontrées dans le monde Horizon 26.3 : une chaîne seule, `{"": nom}`, et `{"id": nom, "properties": …}`. Il reconnaît aussi la forme vanilla `{Name, Properties}`.
  - Il ne charge que les régions dans un rayon autour de l'origine. Les sections entièrement vides ne sont pas stockées.
- **`voxel`** : grille creuse par sections de 16³, au format uniforme, compacté ou dense.
  - Un registre des noms de blocs, avec la liste des blocs traversables : air, eau, lave, plantes, torches, rails, tapis, pousses…
  - Le raycast DDA (Amanatides-Woo) renvoie la distance, le point, la normale et le bloc touché.
- **`scene`** : choix du monde via `RSim.World` dans `settings.json`, ou via la ligne de commande : `--world DOSSIER`, `--origin X,Y,Z`, `--world-radius R`.
  - Sans origine donnée, le point d'apparition du monde est posé sur le premier bloc solide.
- **Physique** : boîte de collision de 0,6 × 0,6 × 0,16 m, déplacement résolu axe par axe (z, x, y), frottement au sol.
  - Un drone qui apparaît dans un bloc est dégagé vers le haut.
  - Les collisions entre drones sont séparées sur l'axe de moindre recouvrement.
- **Capteurs** :
  - **Télémètres** : `MinDistance` 0,2 m, `MaxDistance` 40 m. Sans obstacle, ils renvoient la distance maximale.
  - **Lidar** : 16 canaux, portée 100 m, 100 000 points/s, 10 tours/s par défaut. Le balayage est calculé à la demande : chaque appel rend les points balayés depuis l'appel précédent, au plus un tour.
    - Repère `VehicleInertialFrame` ou `SensorLocalFrame`.
    - Segmentation par identifiant de bloc.
  - Les biais de Gauss-Markov partent maintenant de zéro, comme dans AirSim. Avant, le baromètre démarrait avec jusqu'à 15 m d'écart.
- **Outils** :
  - `examples/world_info` (résumé d'un monde) et `examples/column` (colonne de blocs à un point) ;
  - `tests/python/demo_monde.py` avec `tests/settings/demo_monde.json` : vol scripté dans le monde Horizon.

## 3. Monde Horizon réel

Une copie du monde « New World » de l'instance `mon-horizon` sert aux essais : `level.dat` et 4 régions, dans `C:\Users\LENOVO\dev\rsim-ref\monde_horizon`. La sauvegarde d'origine n'a pas été modifiée.

| Mesure | Valeur |
| --- | --- |
| Régions dans un rayon de 128 m | 2 (240 chunks, 2 181 sections) |
| Types de blocs distincts | 74 |
| Mémoire du monde chargé | 4,7 Mo |
| Temps de chargement | 0,04 à 0,06 s (Linux), 0,12 s (portable) |
| Origine (point d'apparition) | bloc (−368, 71, −80), herbe à Y = 70, conforme à la carte de hauteur `WORLD_SURFACE` |

Vol de démonstration sur le portable, avec le client AirSim d'origine, sans modification :

| Étape | Résultat |
| --- | --- |
| Départ | posé (z = −0,08 m sous le point de départ), aucune collision |
| Avance de 20 m vers le nord à 4 m d'altitude | bloquée à 2,7 m par le feuillage d'un chêne ; collision `minecraft:oak_leaves`, normale (−1, 0, 0) ; la commande expire au bout de 15 s (`False`), comme sous AirSim |
| Écart de 6 m, puis montée à 25 m | réussie |
| Survol de 40 m vers le nord | réussi |
| À 25 m : télémètre vers le sol | 35,4 m (le terrain descend vers le nord) |
| À 25 m : télémètre vers l'avant | 40 m (rien devant, distance maximale) |
| Baromètre à 25 m | 151,3 m pour 148 m attendus (dérive normale du modèle AirSim : écart-type ≈ 3,5 m après 130 s) |
| Lidar, un tour | 8 398 points, z de −17,2 à +17,7 m, 13 blocs différents |
| Ligne de vue vers un point sous le sol | `False` |
| Atterrissage | posé, télémètre sol à 0,2 m (sa distance minimale) |

## 3 bis. Formes exactes des blocs (complément du 2026-12-16)

Les blocs ne sont plus des cubes de 1 m : chaque état de bloc (`oak_slab[type=top]`,
`oak_fence[north=true,…]`…) prend la forme de son **modèle 3D**, lu comme le jeu le lit.

- **Lecture** : fichiers `blockstates` (variantes et multipart avec `OR`/`AND`), modèles et chaîne de
  parents, éléments `from`/`to`, rotations de variante (`x`, `y` par pas de 90°) et rotations d'élément
  (22,5° ou 45°, avec `rescale`).
- **Usage** :
  - les éléments alignés servent aux collisions et aux rayons ;
  - les éléments inclinés (plantes en croix, torches murales, améthystes) et les faces planes (rails, tapis de feuilles, lichen) ne servent qu'aux rayons. Le drone les traverse, le lidar et les télémètres les voient.
- **Sources** :
  - le jar de la version du monde est trouvé tout seul dans `.minecraft\versions\26.3` ;
  - puis viennent les `.hmod` de l'instance Horizon et les sources `--assets` / `RSim.Assets` (dossier, `.jar`, `.zip`, `.hmod`).
  - Un mod de contenu Horizon fournit ses propres `assets/` : ses blocs prennent leur forme sans code en plus.
- **Repli** : les blocs dont le modèle n'a pas d'éléments (rendus à part par le jeu) prennent une forme connue : coffre 14/16, lit 9/16, tête, pot décoré, conduit. Les autres sont des cubes pleins. L'air et les fluides sont vides.

Dans ton monde : 182 états de bloc, dont 162 tirés de leur modèle et 20 de repli (air, eau, lave, coffre). Aucun bloc n'est resté sans modèle. Le chargement des modèles prend 0,2 s.

Vérifié par des tests :

| Cas | Résultat attendu et obtenu |
| --- | --- |
| Atterrissage sur une dalle du bas | posé à 0,5 m au-dessus du sol |
| Vol à 0,75 m dans l'axe d'un poteau ajouté par un mod (`.hmod` d'essai) | passe au-dessus des dalles, s'arrête contre le poteau (`mon_mod:poteau`) au millimètre |
| Même vol décalé d'un mètre | évite le poteau, s'arrête contre le mur plein |
| Vol à 0,25 m | bute sur le bord des dalles |
| Rayons verticaux sur un escalier | 0,5 m sur la partie basse, 1 m sur la marche |
| Jar 26.3 réel | pierre et feuilles pleines, dalle 1/2, escalier 3/4, porte 3/16, clôture fine, herbe sans collision, eau vide |

La démo dans ton monde donne les mêmes résultats de vol. Le lidar distingue 44 à 46 surfaces au lieu de 13, parce que les plantes sont maintenant vues.

## 4. Ressources sur le portable

Mesure pendant le vol de démonstration, monde chargé, sur 134 s :

| | Phase 1 (sol plat, 4 drones) | Phase 2 (monde réel, 1 drone + lidar) |
| --- | --- | --- |
| CPU | 0,7 % d'un cœur | **0,4 % d'un cœur** (0,59 s de CPU en 134 s) ; 0,8 % avec les formes exactes |
| Mémoire | 5 Mo | **10 Mo, 18 Mo au pic** (inchangé avec les formes exactes) |

Le lidar et le monde voxel restent négligeables, loin devant les 1,3 à 1,8 Go et le cœur entier occupés par `parking_v2`.

## 5. Choix faits pendant la phase

| Sujet | Choix | Pourquoi |
| --- | --- | --- |
| Lecture du monde | lecteur Anvil autonome dans rsim-core, sans dépendre des crates d'Horizon | Horizon écrit des fichiers Minecraft standard ; rsim-core reste léger et compile seul |
| Formes des blocs | modèle 3D de chaque état de bloc (D-12) ; liste de blocs traversables gardée en repli sans modèles | demandé : les blocs non pleins et les blocs des mods gardent leur vraie forme |
| Scène de boîtes | coordonnées en mètres NED, sol optionnel | écrire des scènes de test sans passer par Minecraft |
| `simGetWorldExtents` | deux `GeoPoint` (min, max) des blocs chargés ; ±10 km pour le sol plat | format attendu par le client AirSim |
| Télémètre sans obstacle | renvoie `MaxDistance` | comportement d'AirSim |
| Lidar | balayage calculé à l'appel, pas à chaque pas | coût nul tant qu'aucun script ne lit le lidar |
| Biais des capteurs | partent de zéro | comme AirSim ; corrige un écart de départ du baromètre |

## 6. Limites et suites

- Les formes viennent des modèles visuels, pas des boîtes de collision du jeu. La clôture a la hauteur de son modèle (1 m), pas les 1,5 m de sa collision dans le jeu. Le drone heurte les torches et les panneaux comme des objets réels.
- Un élément de modèle qui déborde de sa case n'est vu par les rayons que dans les cases que le rayon traverse. Les collisions, elles, regardent les cases voisines.
- Les objets de scène (`simListSceneObjects`, `simGetObjectPose`, …) attendent la Phase 5. Les images et les caméras attendent la Phase 4.
- Le monde est lu au démarrage. Les blocs modifiés en jeu pendant une simulation ne sont pas vus avant la Phase 3 (pont avec Horizon).
- La sauvegarde Horizon est lue en copie. Il vaut mieux lire une copie qu'une sauvegarde ouverte dans le jeu.
