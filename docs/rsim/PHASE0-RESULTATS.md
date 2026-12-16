# RSim — Résultats de la Phase 0 (inventaire et référence)

Date : 2026-12-16. Référence : [GUIDE-CONVERSION.md](GUIDE-CONVERSION.md), § 8, Phase 0.

Données brutes (hors dépôt, trop volumineuses) : `C:\Users\LENOVO\dev\rsim-ref\phase0_20261216_2117\`
(`resultats.json`, `trajectoires_reference.csv` 14 224 lignes, `ressources.csv`, `settings_effectifs.json`, `log.txt`).
Script de mesure : `C:\Users\LENOVO\dev\rsim-ref\phase0_measure.py` (client msgpack-rpc minimal + types du
`PythonClient` fourni). Rapports de plantage Unreal : `%LOCALAPPDATA%\parking_v2\Saved\Crashes\`.

## 1. Résumé

| Question | Réponse |
| --- | --- |
| Moteur du build | **Unreal Engine 5.4.4** (`++UE5+Release-5.4-CL-35576357`), build Shipping Win64 |
| Version AirSim | client Python **1.8.1** ; serveur : `getServerVersion` = 1, `getMinRequiredClientVersion` = 1 ; serveur RPC **rpclib** (préfixe des erreurs) |
| Format des messages | msgpack-rpc ; les structures (Pose, ImageRequest, YawMode…) sont des **tableaux ordonnés** (`attribute_order`), pas des dictionnaires |
| Le build tourne-t-il sur ce PC ? | **Non, pas durablement** : 3 essais sur 3 se terminent par un **plantage GPU** du rendu Unreal, 39 s à 113 s après le lancement |
| Cause du plantage | `GPU Crash dump Triggered` dans le rendu des caméras AirSim (`UpdateSceneCaptureContent_RenderThread`, passes Translucency et PostProcessing), même sans requête d'image |
| Machine de mesure | portable Intel Core i5-8350U (4 cœurs / 8 fils), **Intel UHD Graphics 620 intégrée**, 7,8 Go de RAM |
| Scripts AirSim de l'utilisateur | **aucun trouvé** sur le PC ; seuls les exemples du `PythonClient` |

Conclusion : le « simulateur trop lourd » n'est pas qu'une impression. Sur ce portable, Unreal 5.4 avec 4 drones
et leurs caméras dépasse la capacité du GPU intégré et plante. C'est la référence à battre : RSim doit tourner
**durablement** sur cette machine, caméras comprises.

## 2. Mesures

### 2.1 Démarrage et ressources (essai du 2026-12-16 21:17)

| Phase | Durée | CPU du jeu (% machine) | CPU machine | RAM du jeu (moy. / max) | RAM machine utilisée |
| --- | --- | --- | --- | --- | --- |
| Démarrage jusqu'au port 41451 | 8,6 s | 6 % | 37 % | 621 Mo / 1 450 Mo | 80 % |
| Stabilisation des 4 drones | 12 s | **46 %** | **99,5 %** | 1 299 Mo / **1 794 Mo** | **94 %** |
| Repos, vol, caméras… | — | non représentatif | — | — | 93 à 97 % |

- Seules les deux premières lignes mesurent un jeu sain : le rendu a planté à 21:18:17, soit 18 s après le début
  de la phase « repos ». Après le plantage, la physique et le serveur RPC d'AirSim continuent dans leurs propres
  threads, mais plus rien n'est rendu.
- La charge GPU n'a **pas pu être mesurée** : le compteur Windows `GPU Engine` n'a rien attribué au processus du
  jeu (0,0 %), ce qui est invalide. À refaire autrement (Phase 6).
- Facteur temps réel de la simulation physique : **0,888** (le temps simulé avance 11 % moins vite que l'horloge
  murale), sur toute la session.
- Fréquence d'interrogation de l'état obtenue : 12,3 Hz par drone (4 drones, un seul client, appels séquentiels).

### 2.2 Vol (physique AirSim, valide même après le plantage du rendu)

| Mesure | Valeur |
| --- | --- |
| `takeoff` | **refusé** pour les 4 drones : « vehicle is already moving » (3,2 à 8 m/s), car ils tombent dès le démarrage |
| Stabilisation par `moveToPosition(0, 0, −5)` à 3 m/s | 11,0 à 11,7 s ; la chute initiale atteint z = +1,3 à +2,4 m |
| Aller 10 m vers le nord, 3 m/s demandés | 5,95 à 5,99 s ; vitesse max 2,87 m/s ; **dépassement jusqu'à x = 12,19 m** |
| Retour 10 m | 6,56 à 6,63 s |
| Dérive en vol stationnaire (rendu planté) | x de 0 à −2,2 m en 2,5 min |
| `land` | ne se termine jamais (45 s) : `landed_state` reste « Flying », aucune collision détectée |
| Après `reset` | les drones retombent sans fin (z = +115 m en 15 s) |

- **Aucune collision n'a été détectée dans les 3 essais** (`collision.has_collided` toujours faux). Les drones
  traversent le sol au démarrage et après `reset` (essai 1 : z = +268 m, chute stabilisée à 8 m/s).
  Deux explications possibles, à départager sur une machine qui fait tourner le build :
  (a) le sol du parking n'a pas de collision sous le point de départ, ou (b) les collisions dépendent du thread
  de jeu Unreal, que le plantage GPU arrête (mais la chute de l'essai 1 a commencé avant le plantage).
- Ces trajectoires sont donc des **références de comportement du contrôleur** (`moveToPosition`, dépassement,
  dérive), pas des références de scène.

### 2.3 Capteurs et caméras (interrogés sur Drone1)

| Capteur | Résultat |
| --- | --- |
| `imu_0`, `imu_1`, `imu_2` | répondent (accélération z ≈ −11,2 m/s² pendant la remontée) |
| `Barometer` | répond (altitude 127,6 m, pression 99 800 Pa, QNH 1013,25) |
| GPS, magnétomètre, télémètre, lidar | absents (« No … with name exist on vehicle »), conforme au `settings.json` |
| Origine géographique | 47,641468° N, −122,140165° O, environ 122 m : l'origine par défaut d'AirSim |
| `simGetImages` | **aucune image obtenue** après le plantage (délai de 40 s dépassé pour chaque type) ; l'essai 1 avait rendu des images 848 × 480 entièrement blanches |

Poses des caméras (`simGetCameraInfo`, Drone1, repère NED du monde) — **correspondance confirmée** :

| Caméra | Nom | Position relative au drone (m) | Orientation |
| --- | --- | --- | --- |
| `0` | `front_center` | (0 ; −0,46 ; 0) | lacet −90° |
| `1` | `front_right` | (+0,125 ; −0,46 ; 0) | lacet −90° |
| `2` | `front_left` | (−0,125 ; −0,46 ; 0) | lacet −90° |
| `3` | `bottom_center` | (0 ; 0 ; +0,12) | vers le bas (q = 0,5 ; −0,5 ; −0,5 ; −0,5) |
| `4` | `back_center` | (0 ; +0,46 ; 0) | lacet +90° |

FOV mesuré : 89,9° pour toutes. Le lacet de −90° de la caméra « avant » laisse penser que le drone de ce build est
modélisé tourné de 90° : à vérifier avant de recopier ces poses dans RSim.

`simGetVehiclePose` et l'état physique ne concordaient pas (z = −0,62 contre −5,18 pour Drone1) : à revérifier
sur une machine où le rendu tient.

## 3. API

### 3.1 Contrat de connexion

`confirmConnection` appelle `ping`, puis compare `getServerVersion` / `getMinRequiredClientVersion` aux valeurs
du client (`getClientVersion` = 1, `getMinRequiredServerVersion` = 1). RSim doit répondre **1** aux deux.

### 3.2 Méthodes RPC du client 1.8.1 (128)

Les exemples `multirotor/` utilisent surtout : `armDisarm` (39 appels), `enableApiControl` (38),
`confirmConnection` (29), `getMultirotorState` (26), `moveToPositionAsync` (18), `takeoffAsync` (17),
`hoverAsync` (12), `moveByVelocityZAsync` (10), `simGetImages` (8), `reset` (8), `landAsync` (7).

- **Multirotor (29)** : `getMultirotorState`, `getRotorStates`, `goHome`, `hover`, `land`, `moveByAngleRatesThrottle`, `moveByAngleRatesZ`, `moveByManual`, `moveByMotorPWMs`, `moveByRC`, `moveByRollPitchYawThrottle`, `moveByRollPitchYawZ`, `moveByRollPitchYawrateThrottle`, `moveByRollPitchYawrateZ`, `moveByVelocity`, `moveByVelocityBodyFrame`, `moveByVelocityZ`, `moveByVelocityZBodyFrame`, `moveOnPath`, `moveToGPS`, `moveToPosition`, `moveToZ`, `rotateByYawRate`, `rotateToYaw`, `setAngleLevelControllerGains`, `setAngleRateControllerGains`, `setPositionControllerGains`, `setVelocityControllerGains`, `takeoff`
- **Voiture (3, hors périmètre)** : `getCarControls`, `getCarState`, `setCarControls`
- **Simulation `sim*` (76)** : `simAddDetectionFilterMeshName`, `simAddVehicle`, `simClearDetectionMeshNames`, `simContinueForFrames`, `simContinueForTime`, `simCreateVoxelGrid`, `simDestroyObject`, `simEnableFocusPlane`, `simEnableManualFocus`, `simEnableWeather`, `simFindLookAtRotation`, `simFlushPersistentMarkers`, `simGetCameraInfo`, `simGetCollisionInfo`, `simGetCurrentFieldOfView`, `simGetDetections`, `simGetDistortionParams`, `simGetFilmbackSettings`, `simGetFocalLength`, `simGetFocusAperture`, `simGetFocusDistance`, `simGetGroundTruthEnvironment`, `simGetGroundTruthKinematics`, `simGetImage`, `simGetImages`, `simGetLensSettings`, `simGetMeshPositionVertexBuffers`, `simGetObjectPose`, `simGetObjectScale`, `simGetPresetFilmbackSettings`, `simGetPresetLensSettings`, `simGetSegmentationObjectID`, `simGetVehiclePose`, `simGetWorldExtents`, `simIsPaused`, `simListAssets`, `simListSceneObjects`, `simListSceneObjectsByTag`, `simLoadLevel`, `simPause`, `simPlotArrows`, `simPlotLineList`, `simPlotLineStrip`, `simPlotPoints`, `simPlotStrings`, `simPlotTransforms`, `simPlotTransformsWithNames`, `simPrintLogMessage`, `simRunConsoleCommand`, `simSetCameraFov`, `simSetCameraPose`, `simSetDetectionFilterRadius`, `simSetDistortionParam`, `simSetExtForce`, `simSetFilmbackSettings`, `simSetFocalLength`, `simSetFocusAperture`, `simSetFocusDistance`, `simSetKinematics`, `simSetLightIntensity`, `simSetObjectMaterial`, `simSetObjectMaterialFromTexture`, `simSetObjectPose`, `simSetObjectScale`, `simSetPresetFilmbackSettings`, `simSetPresetLensSettings`, `simSetSegmentationObjectID`, `simSetTimeOfDay`, `simSetTraceLine`, `simSetVehiclePose`, `simSetWeatherParameter`, `simSetWind`, `simSpawnObject`, `simSwapTextures`, `simTestLineOfSightBetweenPoints`, `simTestLineOfSightToPoint`
- **Véhicule et capteurs, communs (20)** : `armDisarm`, `cancelLastTask`, `enableApiControl`, `getBarometerData`, `getDistanceSensorData`, `getGpsData`, `getHomeGeoPoint`, `getImuData`, `getLidarData`, `getMagnetometerData`, `getMinRequiredClientVersion`, `getServerVersion`, `getSettingsString`, `isApiControlEnabled`, `isRecording`, `listVehicles`, `ping`, `reset`, `startRecording`, `stopRecording`

## 4. Horizon : où brancher RSim

- **Les mods natifs peuvent porter le pont réseau.** Un mod natif est du Rust compilé par le lanceur contre le
  jeu préconstruit de la révision exacte qu'il épingle, et il s'exécute **avec les droits du joueur, hors bac à
  sable** (`docs/modding/src/how-to/native-mods.md`). Il peut donc ouvrir une socket. En contrepartie : API
  « experimental », aucune compatibilité promise entre révisions, et le joueur doit autoriser le code natif
  (`--trust-native-code`). Les mods WebAssembly, eux, sont en bac à sable.
- **Rendu** : `horizon-mod-render` est une « porte de sortie » de rendu brut réservée aux mods natifs, sans
  stabilité promise. C'est la piste pour les caméras (Phase 4).
- **Serveur dédié** : `horizon-server` expose une API de contrôle HTTP (`/api/v1`, 32 points d'entrée, jeton,
  `POST /api/v1/command`). Utile pour un prototype de Phase 3 (téléporter des entités par commande).
- **Socket de contrôle du client** : 118 commandes `horizon-ctl`, statut « preview ».

## 5. Conséquences pour le guide

- R-01 levé : le pont passe par un **mod natif** ou un crate du fork, pas par un mod WebAssembly.
- Nouveaux risques : R-09 (plantage GPU du build de référence), R-10 (aucune collision : comportement du sol
  inconnu), R-11 (second `settings.json` du projet Safran, non disponible).
- D-05 (tolérance de trajectoire) : les trajectoires mesurées suffisent pour le contrôleur ; la comparaison de
  scène attendra une mesure sur une machine qui fait tourner le build.

## 6. Ce qui reste ouvert

1. Refaire les mesures sur une machine avec GPU dédié (ou obtenir des mesures de l'équipe), pour la charge GPU,
   les images et les collisions.
2. Obtenir les scripts réellement utilisés par l'équipe et le `projet AirSim\config\settings.json` cité par le
   simulateur MATLAB du projet Safran/Novalta (ToF 4 m, sonar 7 m, caméra stéréo 640 × 480).
3. Savoir qui a produit `parking_v2` (fork AirSim ou Colosseum ? scène d'origine ?).
