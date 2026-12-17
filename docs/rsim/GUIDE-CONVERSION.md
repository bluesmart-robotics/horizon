# RSim sur Horizon — Guide de conversion

Projet : remplacer le simulateur AirSim/Unreal `parking_v2` par un simulateur léger, construit sur
Horizon (Minecraft Java Edition réécrit en Rust), en gardant le client Python AirSim **inchangé**.

Ce document est la référence du projet : architecture, conventions, périmètre, phases, règles de
travail et décisions. On le met à jour à chaque décision (voir § 11).

| | |
| --- | --- |
| Statut | Phase 4 terminée (voir [PHASE4-RESULTATS.md](PHASE4-RESULTATS.md)) ; Phase 5 (scène de parking) à lancer |
| Dépôt rsim-core | `C:\Users\LENOVO\dev\rsim` (dépôt git local, à publier sous `bluesmart-robotics/rsim`) |
| Machine cible | portable Intel i5-8350U, Intel UHD 620 intégrée, 7,8 Go de RAM : RSim doit y tourner durablement, caméras comprises |
| Fork Horizon | https://github.com/bluesmart-robotics/horizon (clone : `C:\Users\LENOVO\dev\horizon`) |
| Simulateur d'origine | `C:\Users\LENOVO\Downloads\3_Simulateur\3_Simulateur\` (`parking_v2.zip`, `PythonClient.zip`) |
| Chaîne Rust | rustc / cargo 1.100.1 (le dépôt exige ≥ 1.95, édition 2024), MSVC VS 2022 Community |
| Dernière mise à jour | 2026-12-17 (fin de Phase 4) |

---

## 1. Objectif et principes

**Objectif.** Les scripts Python qui pilotent aujourd'hui `parking_v2` doivent tourner sans
modification contre RSim, pour une fraction du coût GPU/CPU/RAM.

**Principes directeurs**

1. **Le contrat, c'est l'API RPC d'AirSim**, pas Unreal. Tout ce que le client Python voit
   (méthodes, types, repères, unités) est reproduit à l'identique. Le reste est libre.
2. **La physique vit hors du jeu.** Minecraft tourne à 20 ticks/s, un multirotor a besoin d'un pas
   de l'ordre de la milliseconde. Le jeu ne fournit que le **monde** (blocs, collisions) et le
   **rendu** (affichage, caméras).
3. **Fork minimal.** Moins on modifie Horizon, moins on souffre quand l'amont avance (plus de
   25 000 PR à ce jour). Le cœur du simulateur est un projet séparé ; le fork ne contient que la
   couche de liaison côté jeu.
4. **Mesurer avant d'optimiser.** On mesure `parking_v2` (Phase 0) pour avoir une référence
   chiffrée, et chaque phase est comparée à elle.
5. **Ne porter que ce qui sert.** On implémente la partie de l'API réellement utilisée par nos
   scripts, pas toute l'API AirSim.

---

## 2. État des lieux (constaté le 2026-12-16)

### 2.1 Simulateur d'origine `parking_v2`

- Build Unreal Engine 5 « Shipping » Windows, **sans code source** : ni `.uproject`, ni `Source/`,
  ni `.uasset`/`.umap`. Assets cuits dans `parking_v2-Windows.ucas` (≈ 835 Mo) et `.pak`.
  Plugin AirSim compilé dans `parking_v2-Win64-Shipping.exe` (134 Mo).
- Le niveau ne peut pas être ouvert dans l'éditeur. **La scène sera reconstruite** (§ 8, Phase 5),
  pas extraite (assets cuits, et droits d'auteur inconnus).
- Moteur : **Unreal Engine 5.4.4** (`++UE5+Release-5.4-CL-35576357`). Serveur RPC rpclib, `getServerVersion` = 1.
  Auteur du build et fork exact (AirSim ou Colosseum) inconnus : à demander à la personne qui l'a fourni.
- **Sur la machine cible, le build plante** (3 essais sur 3, « GPU Crash » dans le rendu des caméras AirSim,
  39 à 113 s après le lancement), et aucune collision n'est détectée : les drones traversent le sol. Détails :
  [PHASE0-RESULTATS.md](PHASE0-RESULTATS.md).

### 2.2 Client Python

- `PythonClient.zip` : paquet `airsim` (`client.py`, `types.py`, `utils.py`, `pfm.py`) et exemples
  (`multirotor/`, `car/`, `computer_vision/`, `reinforcement_learning/`, …). C'est l'AirSim
  « classique » (pas Project AirSim, dont le client s'appelle `projectairsim`), **version 1.8.1**, 128 méthodes RPC.
- **Format des messages** : msgpack-rpc, port 41451 ; les structures sont des **tableaux ordonnés** selon
  `attribute_order` de `types.py` (pas des dictionnaires). C'est le format que rsim-core doit parler.
- Aucun script AirSim de l'équipe n'a été trouvé sur le PC. Le simulateur MATLAB du projet Safran/Novalta est
  **hors périmètre** de ce portage (décision du 2026-12-16).

### 2.3 Configuration à reproduire (`parking_v2/settings.json`)

| Élément | Valeur |
| --- | --- |
| `SettingsVersion` | 1.2 |
| `SimMode` | `Multirotor` |
| Véhicules | `Drone1`…`Drone4`, tous `VehicleType: SimpleFlight` |
| Positions de départ (NED, m) | Drone1 (0, 0, −1), Drone2 (4, 0, −1), Drone3 (0, 4, −1), Drone4 (4, 4, −1) |
| Capteurs par défaut | `imu_0`, `imu_1`, `imu_2` (IMU, `SensorType` 2) et `Barometer` (`SensorType` 1) |
| Paramètres de bruit IMU | `AngularRandomWalk` 0,25–0,4 ; `GyroBiasStability` 4,6 ; `GyroBiasStabilityTau` 500–600 ; `VelocityRandomWalk` 0,24–0,32 ; `AccelBiasStability` 36 ; `AccelBiasStabilityTau` 750–800 |
| Baromètre | `PressureFactorSigma` 0,001825 ; `PressureFactorTau` 3600 ; `UncorrelatedNoiseSigma` 2,7 ; `UpdateFrequency` 50 Hz |
| Caméras (enregistrement) | caméra `0` : `ImageType` 0 et 2 ; caméra `3` : `ImageType` 8 ; pour chaque drone |
| Capture par défaut | 848 × 480, FOV 90°, `MotionBlurAmount` 0, pour `ImageType` 0, 1 et 2 |
| Enregistrement | désactivé (`Enabled: false`), intervalle 0,05 s |

Conséquences :

- `DefaultSensors` **remplace** la liste par défaut d'AirSim : pas de GPS, de magnétomètre, de
  lidar ni de capteur de distance dans cette config. À confirmer à la Phase 0 avec les scripts
  (un script peut quand même appeler `getGpsData`).
- Correspondances **vérifiées** : `ImageType` 0 = Scene, 1 = DepthPlanar, 2 = DepthPerspective,
  8 = OpticalFlow (`types.py`) ; caméras `0`…`4` = `front_center`, `front_right`, `front_left`,
  `bottom_center`, `back_center` (`simGetCameraInfo`), FOV 89,9°. Poses relatives mesurées :
  [PHASE0-RESULTATS.md](PHASE0-RESULTATS.md) § 2.3.
- Origine géographique effective : l'origine par défaut d'AirSim (47,641468° N, −122,140165° O). Les 4 drones
  sont espacés de 4 m vers le nord (x) et l'est (y), ce qui confirme le repère NED.
- **4 drones simultanés** : l'architecture est multi-véhicule dès la Phase 1.

### 2.4 Horizon (fork)

- 82 crates dans le workspace. Ceux qui nous concernent :
  - API de mods : `horizon-mod-api`, `horizon-mod-vocab`, `horizon-mod-host`, `horizon-mod-wasm`,
    `horizon-mod-runtime`, `cargo-horizon-mod`, exemples `horizon-modding-examples` ;
  - monde et serveur : `horizon-world`, `horizon-chunk-store`, `horizon-chunk-codec`,
    `horizon-server`, `horizon-gameplay`, `horizon-protocol` ;
  - pilotage : `horizon-mcp`, `horizon-bots`, et la **socket de contrôle** du jeu
    (`docs/api/agent-control.md`) : localhost TCP avec jeton sous Windows, une commande texte par
    ligne, réponse JSON ; 118 commandes via `horizon-ctl` (état, déplacement, commandes, capture
    d'écran).
- Constats sur l'API de mods (lecture rapide, à approfondir en Phase 0) :
  - création d'entités : `level_spawn_entity` (`horizon-mod-vocab/src/host/levels.rs`) ;
  - lancer de rayon : seulement côté client et dans l'axe de la vue (`raycast(distance)`,
    `horizon-mod-vocab/src/host/client_view.rs`) → **le lidar et les télémètres seront à nous** ;
  - l'API de mods n'expose pas de socket, mais un **mod natif** est du Rust compilé contre la révision exacte
    d'Horizon qu'il épingle et s'exécute avec les droits du joueur, hors bac à sable : il peut ouvrir une socket
    (API « experimental », code natif à autoriser par le joueur). Les mods WebAssembly sont en bac à sable ;
  - `horizon-mod-render` : rendu brut réservé aux mods natifs, sans stabilité promise (piste pour les caméras) ;
  - `horizon-server` expose une API HTTP `/api/v1` (32 points d'entrée, dont `POST /api/v1/command`).
- Installation joueur existante (binaire, ne pas modifier) :
  `%APPDATA%\horizon-launcher\versions\nightly-2026-11-19-f00125f\`, monde `mon-horizon` dans
  `%APPDATA%\horizon\instances\`.

---

## 3. Architecture cible

```
 Scripts Python (client airsim inchangé)
        │  msgpack-rpc, TCP 127.0.0.1:41451
        ▼
 ┌───────────────────────── rsim-core (Rust, processus séparé) ─────────────────────────┐
 │ rpc        serveur msgpack-rpc, compatibilité des noms/types AirSim                   │
 │ settings   lecture de settings.json (format 1.2)                                       │
 │ clock      horloge de simulation, pas fixe, pause / continueForTime                    │
 │ vehicles   N multirotors : physique corps rigide + modèle moteurs/hélices              │
 │ control    contrôleur type simple_flight + tâches (takeoff, land, moveTo…)             │
 │ sensors    IMU, baromètre (+ GPS, mag, distance, lidar si besoin) avec bruits AirSim   │
 │ world      vue du monde voxel : collisions, rayons (DDA)                               │
 │ bridge     échange avec le jeu : poses → jeu ; images ← jeu ; monde ← jeu/fichiers    │
 └────────────────────────────────────────────────────────────────────────────────────────┘
        │  poses des véhicules, requêtes d'images       ▲ images, blocs modifiés
        ▼                                               │
 ┌──────────────────────────── Horizon (fork) ─────────────────────────────────────────────┐
 │ monde de blocs (scène parking), entités « drone » affichées, rendu hors écran des       │
 │ caméras (RGB, profondeur, flux optique), mode --offscreen                               │
 └──────────────────────────────────────────────────────────────────────────────────────────┘
```

**Répartition des responsabilités**

| Fonction | Où | Pourquoi |
| --- | --- | --- |
| API RPC | rsim-core | contrat stable, indépendant du jeu |
| Physique, contrôle, IMU, baromètre | rsim-core | pas fixe rapide, déterminisme, testable sans le jeu |
| Collisions, lidar, distance | rsim-core (lecture du monde) | rayons voxel très bon marché ; pas d'aller-retour vers le jeu |
| Affichage des drones | Horizon | entité synchronisée sur la pose |
| Caméras | Horizon (client) | seul le moteur sait rendre |
| Scène | fichiers de monde Horizon | générée par script (Phase 5) |

**Mode sans jeu.** rsim-core doit tourner **seul** (sol plat, pas de caméras) : c'est le mode
rapide pour la logique de vol, l'apprentissage par renforcement et les tests automatiques.

---

## 4. Conventions

### 4.1 Repères

AirSim utilise **NED** (x Nord, y Est, z Bas), en mètres. Minecraft utilise **x Est, y Haut,
z Sud**. Les deux sont directs. Échelle : **1 bloc = 1 m**.

Conversion position NED → Minecraft (origine NED placée au point `O_mc` du monde) :

```
X_mc = O_mc.x + y_ned
Y_mc = O_mc.y − z_ned
Z_mc = O_mc.z − x_ned
```

Matrice de passage (NED → MC) : `[[0, 1, 0], [0, 0, −1], [−1, 0, 0]]` (déterminant +1, rotation
propre). Les quaternions se convertissent par la même rotation (`q_mc = R · q_ned`), jamais
en inversant des signes « à la main ».

- `O_mc` = l'équivalent du `PlayerStart` d'Unreal. Fixé dans la config de la scène (Phase 5),
  documenté au § 11.
- **Tout ce qui sort par l'API reste en NED.** La conversion n'existe que dans `bridge` et
  `world`, avec des tests aller-retour.

### 4.2 Temps et unités

- Unités SI partout dans rsim-core (m, s, rad, kg, Pa). Degrés uniquement là où l'API AirSim les
  attend (ex. FOV).
- Horodatages au format AirSim (nanosecondes, `TTimePoint`), issus de l'horloge de simulation,
  jamais de l'horloge murale.
- Pas de physique fixe, à figer à la Phase 1 après lecture d'AirLib (ordre de grandeur : la
  milliseconde). Le jeu, lui, suit à 20 ticks/s ; l'affichage interpole.

### 4.3 Nommage et code

- Projet cœur : dépôt `bluesmart-robotics/rsim` (à créer), crates `rsim-*`.
- Code côté jeu dans le fork : un seul crate `horizon-rsim`, derrière une feature désactivée par
  défaut, en respectant la règle des couches du dépôt (`docs/layers.md`).
- Branches du fork : `main` suit l'amont (`horizon-rust/horizon`) sans modification ; le travail va
  sur `rsim/main` et des branches `rsim/<sujet>`.

---

## 5. Périmètre de l'API à reproduire

**Inventaire (Phase 0, fait).** `client.py` 1.8.1 appelle **128 méthodes RPC** : 29 multirotor, 3 voiture
(hors périmètre), 76 `sim*` et 20 communes. Liste complète : [PHASE0-RESULTATS.md](PHASE0-RESULTATS.md) § 3.2.
Aucun script de l'équipe n'ayant été trouvé, les priorités ci-dessous suivent les exemples `multirotor/`
et le `settings.json` ; elles seront revues quand l'équipe fournira ses scripts.

| Groupe | Méthodes RPC (noms vérifiés dans `client.py`) | Priorité |
| --- | --- | --- |
| Connexion | `ping`, `getServerVersion` (→ 1), `getMinRequiredClientVersion` (→ 1), `listVehicles`, `getSettingsString` | P1 |
| Contrôle | `enableApiControl`, `isApiControlEnabled`, `armDisarm` | P1 |
| Tâches de vol | `takeoff`, `land`, `hover`, `goHome`, `moveToPosition`, `moveToZ`, `moveByVelocity`, `moveByVelocityZ`, `moveOnPath`, `rotateToYaw`, `cancelLastTask` | P1 |
| État | `getMultirotorState`, `simGetVehiclePose`, `simSetVehiclePose`, `simGetCollisionInfo`, `getHomeGeoPoint` | P1 |
| Capteurs | `getImuData` (`imu_0`, `imu_1`, `imu_2`), `getBarometerData` (`Barometer`) | P1 |
| Simulation | `reset`, `simPause`, `simIsPaused`, `simContinueForTime`, `simContinueForFrames` | P1 |
| Images | `simGetImages`, `simGetImage` (Scene, DepthPerspective, OpticalFlow), `simGetCameraInfo`, `simSetCameraPose` | P2 |
| Affichage de débogage | `simSetTraceLine`, `simPlot*` | P3 (sans effet accepté) |
| Contrôle bas niveau | `moveByAngleRatesThrottle`, `moveByRollPitchYawZ`, `moveByMotorPWMs` | P3, si utilisé |
| Autres capteurs | `getGpsData`, `getMagnetometerData`, `getDistanceSensorData`, `getLidarData` | P3, si utilisé |
| Monde | `simSpawnObject`, `simListSceneObjects`, `simSetSegmentationObjectID`, météo, heure | P3, si utilisé |

Règles :

- Une méthode non implémentée répond par une **erreur RPC explicite** (`not implemented in RSim:
  <nom>`), jamais par une valeur fausse.
- Les tâches asynchrones (`*Async` côté Python) s'exécutent dans rsim-core, comme dans AirSim, avec
  la même sémantique d'annulation (une nouvelle tâche annule la précédente). Côté serveur, l'appel RPC ne
  répond qu'à la fin de la tâche.
- Les erreurs reprennent la forme rpclib que voit le client (« rpclib: function 'X' (called with N arg(s))
  threw an exception. The exception contained this information: … »), y compris les refus métier mesurés,
  comme `takeoff` refusé si la vitesse du véhicule n'est pas nulle.
- Les structures se (dé)sérialisent en **tableaux ordonnés** selon `attribute_order` (§ 2.2).

---

## 6. Physique et contrôle

**Choix tranché en Phase 1 (décision D-03) : option B**, physique et contrôleur écrits en Rust à partir des
paramètres d'AirSim, sans lier AirLib :

| Option | Pour | Contre |
| --- | --- | --- |
| A. Lier AirLib (C++) en FFI | fidélité maximale, rapide à obtenir | chaîne C++ à maintenir, liaison sur 4 véhicules, moins « Rust » |
| B. Porter en Rust le sous-ensemble utile | code homogène, maîtrisé, testable | plus long, risque d'écart de comportement |

Recommandation : **B, avec AirLib comme oracle**. On porte uniquement le modèle multirotor
(corps rigide, poussée/couple des hélices, traînée), le contrôleur simple_flight et les tâches de
vol, et on compare les trajectoires à `parking_v2` (Phase 6). AirLib est sous licence MIT.

Points d'attention :

- Contact avec le sol et collisions : AABB du drone contre les blocs voisins ; `simGetCollisionInfo`
  doit renvoyer point, normale, profondeur, objet.
- Les 4 drones peuvent se percuter : collisions drone-drone à traiter explicitement.
- Déterminisme : même graine, même pas, mêmes entrées → mêmes sorties (indispensable pour l'RL et
  les tests).

---

## 7. Capteurs et caméras

### 7.1 Capteurs simulés dans rsim-core

- **IMU ×3** et **baromètre** : modèles de bruit d'AirSim (marche aléatoire, stabilité de biais
  avec constante de temps), paramètres lus dans `settings.json` (§ 2.3). Graine par capteur.
- **Lidar / distance** : rayons parcourus case par case (DDA voxel) dans le monde, et contre les
  autres drones. Télémètre : `MinDistance` 0,2 m, `MaxDistance` 40 m, renvoie le maximum sans obstacle.
  Lidar : balayage calculé à l'appel (points balayés depuis l'appel précédent, au plus un tour).
  Coût mesuré : 0,4 % d'un cœur avec un lidar de 100 000 points/s.

### 7.2 Caméras rendues par rsim-core (D-14 ; plan initial : rendu par Horizon)

| Besoin | Approche |
| --- | --- |
| Scene (0), 848×480, FOV 90° | rendu hors écran depuis la pose de la caméra, par drone |
| DepthPerspective (2) | lecture du tampon de profondeur, convertie en distance au centre optique, `float` |
| DepthPlanar (1) | idem, distance le long de l'axe optique |
| OpticalFlow (8), caméra du dessous | le plus délicat : vecteurs de mouvement du moteur s'il en a, sinon calcul depuis profondeur + déplacement de la caméra (exact pour un monde statique) |
| Segmentation (si besoin) | une couleur par type de bloc : quasi gratuit en voxel |

- **Réalisé (Phase 4)** : rendu par lancer de rayons dans rsim-core, contre les formes exactes des blocs,
  textures du jeu et des mods ; profondeur exacte, flux optique depuis profondeur + mouvement de la caméra,
  segmentation par type de bloc. Horizon garde l'affichage en direct (Phase 3).
- Placement des caméras : poses relevées sur `parking_v2` (Phase 0), ramenées dans le repère du drone.
- Synchronisation : une requête `simGetImages` doit rendre l'image **à la pose courante de
  simulation**, pas à la dernière frame affichée.
- Respecter `docs/hdr-passes.md` du dépôt pour toute passe qui lit l'image du monde.

---

## 8. Phases

Chaque phase a un livrable et un critère d'acceptation vérifiable. On ne passe pas à la suivante
sans le critère.

### Phase 0 — Inventaire et référence (terminée le 2026-12-16)

- [x] Lister les scripts Python réellement utilisés : **aucun trouvé sur le PC** ; à obtenir de l'équipe.
- [x] Extraire la liste exhaustive des méthodes RPC de `client.py` (128) ; § 5 mis à jour.
- [x] Identifier les versions : Unreal 5.4.4, client AirSim 1.8.1, serveur rpclib, version d'API 1.
- [~] Mesurer `parking_v2` : CPU et RAM mesurés au démarrage ; le rendu plante ensuite (GPU), donc ni charge
      GPU, ni images, ni mesure sans caméras. À compléter sur une machine avec GPU dédié.
- [~] Trajectoires de référence : stabilisation, aller-retour de 10 m et atterrissage enregistrés pour le
      contrôleur ; pas de référence de sol (aucune collision détectée).
- [x] Lire la doc Horizon : le pont passe par un mod natif ou un crate du fork (§ 2.4).

**Acceptation** : § 2 et § 5 à jour ; mesures dans [PHASE0-RESULTATS.md](PHASE0-RESULTATS.md) et données brutes
dans `C:\Users\LENOVO\dev\rsim-ref\phase0_20261216_2117\` (le dépôt rsim n'existe pas encore).

### Phase 1 — rsim-core autonome (terminée le 2026-12-16)

- [x] Serveur msgpack-rpc sur 41451, méthodes P1 du § 5 ; les 128 méthodes du client sont connues, les autres
      renvoient `not implemented in RSim: …`.
- [x] Lecture de `settings.json` (véhicules, positions, capteurs, `ClockSpeed`, `OriginGeopoint`).
- [x] 4 multirotors, physique, contrôleur, tâches de vol ; sol plat à z = 0.
- [x] IMU ×3 et baromètre bruités (modèles et paramètres d'AirSim), GPS et magnétomètre simplifiés.
- [x] Module `msgpackrpc` de remplacement (`tools/python`) : le client AirSim d'origine ne s'installe plus
      sur Python 3.10+.

**Acceptation** : atteinte. 7 exemples AirSim non modifiés réussissent, 2 (`hello_drone`,
`multi_agent_drone`) vont jusqu'à la demande d'images (Phase 4) ; 29 tests Rust verts, dont le déterminisme.
Détails et mesures : [PHASE1-RESULTATS.md](PHASE1-RESULTATS.md).

### Phase 2 — Monde voxel (terminée le 2026-12-16)

- [x] Lecture des blocs d'un monde Horizon : lecteur Anvil autonome dans rsim-core (D-10), régions dans un
      rayon autour de l'origine ; aussi une scène de boîtes en mètres NED pour les tests.
- [x] Collisions drone/blocs et drone/drone ; `simGetCollisionInfo` (nom du bloc ou du drone, normale).
- [x] Forme exacte des blocs non pleins et des blocs de mods, d'après leurs modèles 3D (D-12).
- [x] Télémètres et lidar par DDA ; `simTestLineOfSight*`, `simGetWorldExtents`.

**Acceptation** : atteinte. Mur : le drone s'arrête et la collision est signalée (test, et
`minecraft:oak_leaves` dans le monde réel) ; lidar de test : tous les points sur la géométrie connue.
48 tests Rust verts. Détails et mesures : [PHASE2-RESULTATS.md](PHASE2-RESULTATS.md).

### Phase 3 — Visualisation dans Horizon (terminée le 2026-12-16)

- [x] Poses envoyées par la socket de contrôle, une commande par tick, appliquées par le datapack `rsim` à des
      entités `block_display` (7 pièces par drone, attitude comprise) ; option `--horizon` de rsim (D-13).
- [~] Version durable : le pont par datapack l'est (aucun code d'Horizon touché, marche aussi en vanilla) ;
      le mod natif `horizon-rsim` est reporté à la Phase 4, où le rendu des caméras l'exige.

**Acceptation** : atteinte, 4 drones à 19–20 images/s (une par tick), vérifiés par captures en vol.
Détails : [PHASE3-RESULTATS.md](PHASE3-RESULTATS.md).

### Phase 4 — Caméras (terminée le 2026-12-17)

- [x] Rendu multi-caméras (rsim-core, D-14) : les 10 types d'image, dont Scene, DepthPerspective, DepthPlanar,
      Segmentation et OpticalFlow ; caméras par défaut, `Cameras`, `CameraDefaults`, `ExternalCameras`.
- [x] `simGetImages` / `simGetImage` aux formats attendus (PNG, octets BGR, `float`) ; `simGetCameraInfo`,
      `simSetCameraPose`, `simSetCameraFov`, segmentation par nom.

**Acceptation** : atteinte. Les 9 exemples AirSim passent (dont `hello_drone` et `multi_agent_drone`) ;
profondeur exacte pixel par pixel sur la scène de boîtes. Détails : [PHASE4-RESULTATS.md](PHASE4-RESULTATS.md).

### Phase 5 — Scène de parking

- [ ] Relever la scène d'origine (captures, dimensions) ; fixer `O_mc`.
- [ ] Générer le parking en blocs par script (sol, marquages, obstacles, véhicules garés).

**Acceptation** : les positions de départ des 4 drones tombent au même endroit relatif que dans
`parking_v2`.

### Phase 6 — Performance et validation

- [ ] Mêmes mesures qu'en Phase 0, sur RSim (avec et sans jeu).
- [ ] Comparaison des trajectoires de référence (écart maximal toléré à définir : D-05).

**Acceptation** : gain chiffré documenté ; écarts de trajectoire dans la tolérance.

---

## 9. Règles de travail

Reprises de `AGENTS.md` du dépôt Horizon (valables pour le fork) et propres au projet :

- **Ne jamais committer de fichiers Mojang** (jars, assets, sources décompilées, `.local/`). Hook :
  `git config core.hooksPath .githooks`.
- **Isoler chaque exécution du jeu** : `HORIZON_HOME`, `HORIZON_LAUNCHER_HOME`, `XDG_DATA_HOME`,
  `XDG_CONFIG_HOME` pointés vers un dossier temporaire, `HORIZON_LAUNCHER_NO_SELF_UPDATE=1`,
  `HORIZON_NO_AUDIO=1`, et `--game-dir <dossier temporaire>`. Ne jamais toucher à l'installation
  joueur (`%APPDATA%\horizon*`).
- **Exécutions de test hors écran** : `--offscreen`, pour ne pas prendre l'écran.
- **Compiler sobrement** : `cargo check -p <crate>` pendant l'édition ; `cargo build --profile fast
  -p horizon-game` seulement pour lancer le jeu ; jamais `cargo build -p horizon-client` à chaque
  modification.
- **Tout ce qui tourne chez l'utilisateur est en Rust** ; Python seulement pour les outils et les
  tests (et le client AirSim, qui est hors projet).
- **Tests** : comportement observable, valeurs attendues indépendantes (AirLib, mesures
  `parking_v2`), pas de tests de détails d'implémentation.
- **Synchroniser l'amont régulièrement** : `main` du fork ← `horizon-rust/horizon`, puis rebase de
  `rsim/main`.
- **Contribuer à l'amont** (si un jour) : suivre `CONTRIBUTING.md` et `GOVERNANCE.md` (PR < ~3000
  lignes, `/claim`, marquage des messages d'agent).

---

## 10. Risques et points ouverts

| # | Risque / question | Impact | Action |
| --- | --- | --- | --- |
| R-01 | ~~Les mods ne peuvent pas ouvrir de socket~~ | levé | un mod natif (Rust, hors bac à sable) le peut ; contrepartie : API expérimentale, révision épinglée |
| R-02 | 20 ticks/s du jeu vs physique rapide | affichage saccadé, images désynchronisées | physique dans rsim-core ; interpolation ; rendu à la demande |
| R-03 | ~~OpticalFlow (caméra 3) difficile à produire~~ | levé | calculé depuis profondeur + mouvement de la caméra (Phase 4) ; objets mobiles non vus par le flux |
| R-04 | Monde en cubes de 1 m | perception peu représentative du réel | acceptable pour la logique de vol ; à ne pas utiliser pour valider de la perception réelle |
| R-05 | Divergence avec l'amont Horizon | coût de maintenance | fork minimal, synchro régulière |
| R-06 | Code amont largement écrit par des agents, pas toujours relu | fiabilité | tests propres sur nos chemins critiques |
| R-07 | Horizon exige les fichiers de jeu de la copie Minecraft de l'utilisateur | licence, diffusion | usage interne OK ; usage commercial ou diffusion BSR à vérifier (pas un avis juridique) |
| R-08 | Auteur et fork exact de `parking_v2` inconnus (Unreal 5.4.4 et API 1 connus) | fidélité | demander au fournisseur du build |
| R-09 | Le build de référence plante sur la machine cible (GPU) | pas de référence d'images ni de charge GPU | mesurer sur une machine avec GPU dédié, ou obtenir des mesures de l'équipe |
| R-10 | Aucune collision détectée dans `parking_v2` ; comportement réel du sol inconnu | référence de scène, `land`, `simGetCollisionInfo` | revérifier sur une machine où le rendu tient |
| R-11 | ~~Second `settings.json` du projet Safran~~ | hors périmètre | simulateur MATLAB écarté du portage (2026-12-16) |
| R-12 | Le contrôleur de RSim est plus vif que `simple_flight` (aller de 10 m : 3,5 s contre 6,0 s ; dépassement 0,4 m contre 2,2 m) | scripts réglés sur AirSim | profil « simple_flight » à caler en Phase 6 (D-05) |
| R-14 | ~~Demi-blocs, escaliers, clôtures traités comme des cubes pleins~~ | levé | formes tirées des modèles 3D (D-12) ; reste : formes visuelles et non boîtes de collision du jeu (clôture de 1 m et non 1,5 m) |
| R-15 | Le monde est lu une fois au démarrage, depuis une copie de la sauvegarde | blocs modifiés en jeu non vus | pont avec Horizon en Phase 3 |
| R-16 | La socket de contrôle n'exécute qu'une commande par tick ; Horizon tombe à 10 images/s après une minute d'inactivité (`inactivityFpsLimit`) | cadence d'affichage | une commande groupée par tick + datapack ; réglage `minimized` dans le dossier de jeu de test |
| R-17 | La Nightly installée (2026-11-19) n'a pas `camera pose` | captures sans déplacer le joueur | mettre à jour Horizon avant la Phase 4, ou rendu par mod natif |
| R-18 | Coût du rendu sur le portable : ~0,4 s par image 848 × 480 (mesure gênée par une autre compilation) | cadence des scripts d'images | un rendu par caméra et par appel ; baisser la résolution ; paralléliser les drones si besoin |
| R-19 | Écarts de format : palette de segmentation propre à RSim, flux en pixels/s, ciel à 10 000 m, rendu Minecraft (pas Unreal) | scripts qui dépendent des couleurs de segmentation d'AirSim | `simSetSegmentationObjectID` ; documenté dans PHASE4-RESULTATS § 5 |
| R-13 | Comportements supposés, non vérifiés sur AirSim : montée et vitesse du décollage (3 m, 0,5 m/s), vitesse d'atterrissage (0,5 m/s), fin de `moveByVelocity` (vol stationnaire), `goHome` (retour à l'altitude courante), repère de `simGetVehiclePose`, textes d'erreur hors capteurs | fidélité | vérifier sur une machine où `parking_v2` tourne |

---

## 11. Journal des décisions

| ID | Date | Décision | Statut |
| --- | --- | --- | --- |
| D-01 | 2026-12-16 | Base moteur : fork Horizon `bluesmart-robotics/horizon` | acté |
| D-02 | 2026-12-16 | Physique, contrôle, capteurs non visuels et API dans un processus séparé `rsim-core` | proposé |
| D-03 | 2026-12-16 | Portage Rust (B) : physique, contrôleur et capteurs réécrits avec les paramètres d'AirSim | acté |
| D-04 | — | Valeur de `O_mc` (origine NED dans le monde) | Phase 5 |
| D-05 | — | Tolérance de trajectoire RSim vs `parking_v2` : comparer d'abord le contrôleur (temps d'aller-retour 10 m ≈ 6,0 / 6,6 s, dépassement ≈ 2,2 m), la scène plus tard | à fixer en Phase 1 |
| D-06 | 2026-12-16 | Pont jeu : socket de contrôle ou API `/api/v1` pour le prototype, puis **mod natif** ou crate `horizon-rsim` | remplacé par D-13 |
| D-07 | 2026-12-16 | Machine cible = le portable (i5-8350U, UHD 620, 7,8 Go) ; critère de succès : 4 drones et leurs caméras sans plantage | proposé |
| D-08 | 2026-12-16 | rsim-core dans un dépôt séparé (`C:\Users\LENOVO\dev\rsim`), un seul crate `rsim-core` (bibliothèque + exécutable `rsim`) pour l'instant | acté |
| D-09 | 2026-12-16 | Simulateur MATLAB Safran/Novalta hors périmètre | acté |
| D-10 | 2026-12-16 | Monde lu par un lecteur Anvil autonome dans rsim-core (pas de dépendance aux crates d'Horizon) ; choix via `RSim.World` ou `--world` | acté |
| D-12 | 2026-12-16 | Forme de chaque état de bloc = son modèle 3D (`blockstates` + `models`), lu dans le jar du jeu, les `.hmod` de l'instance et les sources `--assets` ; éléments inclinés et faces planes vus par les rayons seulement | acté |
| D-13 | 2026-12-16 | Affichage par socket de contrôle + datapack `rsim` (block_display interpolés), pas de mod natif en Phase 3 ; mod natif réservé aux caméras (Phase 4) | acté |
| D-14 | 2026-12-17 | Caméras rendues par rsim-core (lancer de rayons dans le monde voxel, textures du jeu), pas par Horizon : profondeur exacte, sans jeu ni GPU, déterministe | acté |
| D-11 | 2026-12-16 | Nom de l'outil : « RSim » (repris d'une dictée de « AirSim ») ; à confirmer ou remplacer | proposé |

---

## 12. Glossaire

- **AirLib** : bibliothèque C++ d'AirSim, indépendante d'Unreal (physique, capteurs, contrôleurs,
  API).
- **simple_flight** : contrôleur de vol intégré d'AirSim (`VehicleType: SimpleFlight`).
- **AirSim** : simulateur open source de Microsoft (abandonné en 2022) dont `parking_v2` est construit ;
  c'est son API et son client Python que l'on garde.
- **RSim** : nom de travail de notre nouvel outil (rsim-core + Horizon), qui remplace `parking_v2`.
- **NED** : repère North-East-Down utilisé par AirSim.
- **DDA** : parcours d'un rayon case par case dans une grille de voxels.
- **Socket de contrôle** : interface texte/JSON du client Horizon, utilisée par `horizon-ctl` et le
  serveur MCP.
- **`O_mc`** : position, dans le monde Minecraft, de l'origine NED de la simulation.
