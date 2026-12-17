# RSim — Résultats de la Phase 4 (caméras)

Date : 2026-12-17. Référence : [GUIDE-CONVERSION.md](GUIDE-CONVERSION.md), § 8, Phase 4.
Code : `C:\Users\LENOVO\dev\rsim` (modules `camera`, `render`, `textures`, API d'images).

## 1. Résumé

| | Résultat |
| --- | --- |
| `simGetImages`, `simGetImage` | les 10 types d'image d'AirSim, en PNG, en octets bruts (BGR) ou en `float` |
| Caméras | les 5 caméras par défaut (`0`…`4`, poses relevées sur `parking_v2`), `Cameras`, `CameraDefaults`, `CaptureSettings` par type, `ExternalCameras` |
| Autres méthodes | `simGetCameraInfo`, `simSetCameraPose`, `simSetCameraFov`, `simGetDistortionParams`, `simSetSegmentationObjectID`, `simGetSegmentationObjectID` |
| Exemples AirSim non modifiés | **les 9 réussissent**, dont `hello_drone` et `multi_agent_drone`, qui s'arrêtaient aux images depuis la Phase 1 |
| Profondeur sur scène connue | exacte pour chaque pixel (écart < 1 mm), profondeur planaire constante sur un mur face à la caméra |
| Temps d'une image 848 × 480 | 210 ms (Linux, 2 cœurs) ; 430 ms sur le portable pendant une autre compilation |
| Mémoire de RSim avec 4 drones et images | 45 Mo au pic |
| Tests Rust | 69 (Linux et Windows), clippy sans avertissement |

**Acceptation** : atteinte. Les scripts de capture d'images tournent sans modification, et la profondeur est vérifiée sur une scène de géométrie connue.

## 2. Le choix : RSim rend ses images lui-même (D-14)

Le guide prévoyait de faire rendre les caméras par Horizon. Je ne l'ai pas fait, pour trois raisons :

- la Nightly installée ne sait pas rendre plusieurs caméras hors écran ni renvoyer leur profondeur (`camera pose` n'y existe même pas, R-17) ;
- la socket de contrôle n'exécute qu'une commande par tick (R-16) ;
- un mod natif de rendu demanderait le SDK d'Horizon et le GPU intégré pour 4 drones × 2 à 3 caméras, celui-là même sur lequel `parking_v2` plantait.

RSim lance donc un rayon par pixel dans son monde voxel, contre les **mêmes formes de blocs** que les collisions, le lidar et les télémètres :

- **Profondeur** (DepthPerspective, DepthPlanar, DepthVis, DisparityNormalized) : exacte par construction, cohérente avec les autres capteurs.
- **Scene** : textures des blocs lues dans le jar du jeu et dans les mods (faces, UV et rotations des modèles), teintes de biome par défaut pour l'herbe, le feuillage et l'eau, éclairage par face comme Minecraft, ciel en dégradé, brouillard au-delà de 150 m.
  - Les texels transparents (herbes, fleurs, rails) laissent passer le rayon.
  - L'eau est translucide, et le fond s'assombrit avec l'épaisseur traversée.
- **Autres drones** : dessinés avec le même modèle que dans Horizon (corps de couleur, bras, rotors), visibles dans toutes les images, y compris en profondeur et en segmentation. Un drone ne se voit pas lui-même.
- **Segmentation / Infrared** : un identifiant par type de bloc et par drone, réglable par `simSetSegmentationObjectID` (nom ou expression régulière).
- **SurfaceNormals** : normales dans le repère de la caméra.
- **OpticalFlow / OpticalFlowVis** : flux calculé à partir du mouvement de la caméra (vitesse et rotation du drone) et de la profondeur de chaque pixel. Il est exact pour une scène immobile, ce qui règle R-03 pour la caméra du dessous de `parking_v2`.
- **Synchronisation** : chaque image est rendue à la pose de simulation au moment de l'appel. Les poses sont prises sous verrou, puis le rendu se fait hors verrou, sans bloquer la physique ni les autres appels.

Avantage : RSim produit ses images seul, sans jeu ouvert. Le mode rapide sans rendu (apprentissage, tests automatiques) a maintenant aussi des caméras. Horizon reste l'affichage en direct (Phase 3).

## 3. Vérifications

| Vérification | Résultat |
| --- | --- |
| Scène de boîtes (sol, mur à 10 m, cube) : profondeur perspective de chaque pixel d'une image 64 × 48 | égale au calcul analytique à 1 mm près, sur le sol, le mur et le ciel |
| Profondeur planaire sur le mur | 10,000 m sur tous ses pixels |
| Segmentation | briques, pierre, chêne et ciel (0) aux pixels attendus |
| Flux optique, caméra qui avance à 2 m/s face au mur | divergent depuis le centre ; valeur égale au calcul analytique à 5 % près |
| Drone vu par une autre caméra | Drone2 visible, à la bonne distance, avec sa segmentation |
| `hello_drone` (réglages par défaut) | 4 images : DepthVis PNG, DepthPerspective `float` (fichier PFM), Scene PNG, Scene brute 256 × 144 × 3 |
| `multi_agent_drone` (réglages `parking_v2`) | images de Drone1 et Drone2 |
| Tous les exemples, réglages `parking_v2` | 9/9, Linux et Windows (`hello_drone` lancé avec les réglages par défaut, voir § 5) |
| Images `parking_v2` dans ton monde, 4 drones, 3 captures chacun (`tests/python/images_parking.py`) | caméra 0 en Scene 848 × 480 (PNG lisible) et DepthPerspective 848 × 480 (407 040 valeurs) ; caméra 3 en OpticalFlow 256 × 144 × 2 ; 12 appels, 0,71 s en moyenne sur le portable |

## 4. Performances

| Machine | Image 848 × 480 | Image 256 × 144 |
| --- | --- | --- |
| Espace de travail Linux, 2 cœurs | 210 ms | 23 ms |
| Portable (i5-8350U à 1,7 GHz, 8 fils), pendant une compilation d'Horizon lancée à côté | 430 ms | — |

- Un appel `simGetImages` qui demande Scene et DepthPerspective de la même caméra ne fait qu'**un** rendu.
- Le temps est proportionnel au nombre de pixels : en 424 × 240, il est divisé par 4.
- Optimisations :
  - saut direct des sections vides et des briques de 4³ blocs vides ;
  - arrêt des rayons sortis de la zone chargée ;
  - table de sections à hachage rapide ;
  - après un texel transparent, le rayon repart du point touché.
  - Au total, le temps a été divisé par 2,6 par rapport à la première version.
- Le portable n'était pas au repos pendant les mesures. Une autre compilation tournait (`cargo build --profile fast -p horizon-game -j 3`, que je n'ai pas lancée), donc les chiffres du portable sont pessimistes.

## 5. Écarts connus avec AirSim

- **Rendu** : textures Minecraft et éclairage simple, sans ombres ni réflexions. Les images ne ressemblent pas à celles d'Unreal ; pour la perception réelle, R-04 s'applique toujours.
- **Palette de segmentation** : RSim a sa propre palette (256 couleurs fixes), pas celle d'AirSim (`seg_rgbs.txt`, absente du client).
- **Flux optique** :
  - en pixels par seconde, (u vers la droite, v vers le bas), deux valeurs par pixel ;
  - les objets mobiles (autres drones) n'y apparaissent que par le mouvement de la caméra.
- **Ciel** : profondeur de 10 000 m, segmentation 0. Portée du rendu : 250 m.
- **Format** : les images brutes non compressées sont en BGR (comme AirSim, utilisables directement avec OpenCV) ; les PNG sont en RGB.
- **Poses des caméras** : celles relevées sur `parking_v2`, ramenées dans le repère du drone (avant à 0,46 m, dessous à 0,12 m). La Phase 0 avait noté un lacet de −90° qui reste à confirmer sur une machine où `parking_v2` tourne.
- **`hello_drone`** lit le magnétomètre. Avec les réglages `parking_v2`, qui n'en ont pas, RSim renvoie la même erreur qu'AirSim. Le test d'acceptation le lance donc avec les réglages par défaut.
- **NumPy 2** a supprimé `np.fromstring` en mode binaire, qu'utilisent les exemples d'AirSim. Le lanceur de tests le redirige vers `np.frombuffer` ; un script personnel devra faire de même avec NumPy 2.
- **Reset** : `reset()` garde maintenant le contrôle par l'API, comme AirSim. `hello_drone` désarme juste après.

## 6. Suite

- **Phase 5** : scène de parking en blocs. Les caméras la verront telle quelle.
- Si les caméras doivent tourner plus vite :
  - rendre les drones en parallèle plutôt que l'un après l'autre ;
  - garder une image en cache tant que la pose ne change pas ;
  - réduire les résolutions dans `settings.json`.
