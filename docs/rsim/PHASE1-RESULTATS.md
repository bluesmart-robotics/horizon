# RSim — Résultats de la Phase 1 (rsim-core autonome)

Date : 2026-12-16. Référence : [GUIDE-CONVERSION.md](GUIDE-CONVERSION.md), § 8, Phase 1.
Code : `C:\Users\LENOVO\dev\rsim` (dépôt git local ; README, tests et outils inclus).

## 1. Résumé

| | `parking_v2` (Unreal 5.4 + AirSim) | RSim (Phase 1) |
| --- | --- | --- |
| Tourne sur le portable cible | non : plantage GPU en 39 à 113 s | oui |
| Démarrage jusqu'au port 41451 | 8,6 s | immédiat |
| CPU pendant la mission à 4 drones | 46 % de la machine (99,5 % au total) | **0,09 % de la machine** (0,7 % d'un cœur, pic 6,1 %) |
| Mémoire | 1,3 Go en moyenne, 1,8 Go au pic | **5 Mo** |
| Collisions avec le sol | aucune détectée (les drones traversent le sol) | sol plat, contact signalé (`Ground`) |
| Images | plantage | pas encore (Phase 4) |
| Temps de compilation (portable) | — | 34 s |

Ce comparatif porte sur la physique, le contrôle et l'API, sans rendu. Le vrai coût des caméras sera
mesuré en Phase 4.

## 2. Ce qui a été construit

- **`rsim-core`** (Rust, aucune dépendance lourde : `rmpv`, `serde_json`) :
  - `rpc` : serveur msgpack-rpc au protocole de rpclib ; plusieurs requêtes en parallèle sur une même
    connexion (appels `*Async`), réponses dans l'ordre de fin ;
  - `api` : encodage des structures en tableaux ordonnés comme `airsim/types.py`, aiguillage des méthodes,
    erreurs au format rpclib ;
  - `settings` : `settings.json` 1.2 (véhicules, capteurs, `ClockSpeed`, `OriginGeopoint`), recherche dans
    l'ordre d'AirSim ;
  - `physics` : quadrirotor en X aux paramètres du quadrirotor générique d'AirSim (1 kg, 4,18 N max par
    moteur, constante de temps 5 ms), traînée calée sur la chute à 7,98 m/s mesurée en Phase 0, sol plat ;
  - `control` : cascade position → vitesse → attitude → vitesses angulaires → répartition moteurs ;
  - `world` : tâches de vol en temps simulé (une nouvelle commande annule la précédente, qui répond `false`),
    pause, `simContinueForTime`, `reset` ;
  - `sensors` : IMU et baromètre avec les modèles de bruit d'AirSim, GPS et magnétomètre simplifiés ;
  - `runner` : pas de 3 ms cadencé par lots sur l'horloge murale × `ClockSpeed` (insensible à la
    granularité du `sleep` de Windows), ou `--fast`.
- **`tools/python/msgpackrpc`** : remplacement de `msgpack-rpc-python`, qui ne s'installe plus sur
  Python 3.10+. Fonctionne aussi contre un vrai serveur AirSim.
- **Tests** : 29 tests Rust (dont déterminisme, chute libre, contrôleur, tâches, format des structures,
  texte d'erreur) ; `tests/python/acceptance.py` lance des exemples AirSim non modifiés ;
  `compare_phase0.py` rejoue la mission de référence ; `measure_resources.py` mesure CPU et RAM.

## 3. Acceptation : exemples AirSim non modifiés

Lancés par `acceptance.py`, qui démarre un serveur neuf par exemple et acquitte `airsim.wait_key`.

| Exemple | Linux (atelier) | Windows (portable) |
| --- | --- | --- |
| `takeoff.py` | OK, 12,9 s | OK, 13,2 s |
| `land.py` | OK | OK |
| `box.py` (vitesses + lacet) | OK, 62,7 s | OK, 63,0 s |
| `reset_test_drone.py` | OK, 10,5 s | OK, 10,8 s |
| `pause_continue_drone.py` (pause, `simContinueForTime`) | OK, 186,1 s | non relancé |
| `path.py` (`moveOnPath`, 510 m à 30 m d'altitude) | OK, 152,6 s | non relancé |
| `survey.py` (réduit : 20 m, 10 m d'altitude) | OK, 65,5 s | OK, 65,9 s |
| `multi_agent_drone.py` (2 drones) | OK jusqu'aux images | OK jusqu'aux images, 9,2 s |
| `hello_drone.py` (réglages par défaut) | OK jusqu'aux images | OK jusqu'aux images, 10,0 s |

Fidélité vérifiée : avec le `settings.json` de `parking_v2`, qui ne déclare pas de magnétomètre,
`hello_drone.py` reçoit **mot pour mot** l'erreur du vrai serveur (« No magnetometer with name  exist on
vehicle. »). Le refus de `takeoff` pendant une chute reprend aussi le texte mesuré sur `parking_v2`.

## 4. Comparaison avec la référence de la Phase 0

Même mission que sur `parking_v2` (4 drones en parallèle, montée à 5 m, aller-retour de 10 m vers le
nord à 3 m/s, atterrissage) :

| Grandeur | `parking_v2` | RSim | Écart |
| --- | --- | --- | --- |
| Aller 10 m à 3 m/s | 5,95 à 5,99 s | 3,48 s | RSim plus vif |
| Retour 10 m | 6,56 à 6,63 s | 3,25 s | RSim plus vif |
| Dépassement à l'aller (x max) | 12,19 m | 10,44 m | 2,2 m contre 0,4 m |
| Atterrissage | ne se termine pas (pas de sol) | 12,6 s depuis 5 m | — |
| Position au repos | chute sans fin | z = +1 m (posé 1 m sous le point de départ) | — |
| Écart GPS Drone1/Drone2 | 4,0 m (3,5933e-5° de latitude) | identique (test unitaire) | aucun |
| Pression à 128 m | 99 800,6 Pa | 99 795 Pa + bruit | dans le bruit |

Le contrôleur de RSim suit mieux la consigne que `simple_flight`. Pour des scripts réglés sur AirSim
(temporisations, tolérances), il faudra un profil qui reproduise sa mollesse et son dépassement :
risque R-12, à traiter en Phase 6 avec la tolérance D-05.

## 5. Hypothèses à confronter à AirSim (R-13)

Non vérifiables tant que `parking_v2` plante sur le portable :

- `takeoff` : montée de 3 m à 0,5 m/s ; `land` : descente à 0,5 m/s, fin après 0,5 s au sol.
- Fin d'un `moveByVelocity*` : vol stationnaire sur place.
- `goHome` : retour au point de départ à l'altitude courante, sans atterrissage.
- `simGetVehiclePose` : même repère que l'état (relatif au point de départ).
- `simContinueForFrames` : une image = 1/60 s.
- Textes d'erreur hors capteurs et hors `takeoff` (API non activée, drone non armé) : propres à RSim.
- Armer un drone : moteurs au ralenti, sans consigne (un drone armé en l'air continue de tomber).

## 6. Pas encore fait

- Images, caméras, télémètres, lidar, scène, objets : erreur explicite, prévus en Phases 2, 4 et 5.
- Collisions entre drones et avec des obstacles : Phase 2 (monde voxel).
- Commandes bas niveau (`moveByMotorPWMs`, `moveByAngleRatesThrottle`, `moveByRC`…) et réglage des gains
  (`set*ControllerGains`) : erreur explicite.
- Publication du dépôt sur GitHub (`bluesmart-robotics/rsim`).
