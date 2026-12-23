# bevy_anime_terrain

Plugin Bevy 0.20 pour générer des terrains d'herbe au style anime, d'après le
[tutoriel Blender de trungduyng](https://trungduyng.substack.com/p/anime-grass-tutorial-blender).

![falaises de craie](docs/images/falaises.jpg)

```
cargo run --example demo
```

Les cartes de `assets/maps`, avec une caméra qui tourne autour :

```
cargo run --example map                 # example
cargo run --example map -- arboretum    # un parc d'arbres, et des rayons de soleil
cargo run --example map -- stelvio      # le col du Stelvio, relief et routes réels
cargo run --example map -- galibier     # le col du Galibier et son tunnel
cargo run --example map -- falaises     # des falaises de craie, la mer, des moutons
```

| Commande | Effet |
|---|---|
| Clic gauche | faire pousser l'herbe |
| Maj + clic gauche | creuser un chemin |
| Glisser clic droit / clic milieu / molette | tourner / déplacer / zoomer |
| Flèches | avancer le long du sol |
| 1, 2, 3 | prairies : verte, ensoleillée, automne |
| 4 | mer de coquelicots |
| 5 | champ de bataille 14-18 |
| 6 | routes modernes |
| 7, 8, 9 | montagnes, îles, hiver |
| R | nouveau terrain |
| G | taille de la carte : 100 m, 1 km, 3 km |

| | |
|---|---|
| ![heure dorée](docs/images/sun_golden.jpg)<br>Heure dorée, `sun.y` = 17 | ![couchant](docs/images/sun_sunset.jpg)<br>Couchant, `sun.y` = 7 |
| ![arbres](docs/images/trees.jpg)<br>Arbres faits de bouquets peints | ![Stelvio](docs/images/stelvio.jpg)<br>Le col du Stelvio, relief et routes réels |
| ![rayons de soleil](docs/images/sunbeams.jpg)<br>Rayons de soleil posés à la main | ![pont](docs/images/bridge.jpg)<br>Ponts et tunnels |
| ![moutons sur la falaise](docs/images/falaises_moutons.jpg)<br>Prairie au bord de la falaise, `map -- falaises` | ![tunnel du Galibier](docs/images/galibier_tunnel.jpg)<br>Le tunnel du Galibier, tiré d'OpenStreetMap |
| ![falaises vues de la mer](docs/images/falaises_mer.jpg)<br>Les falaises vues de la mer | ![prairie](docs/images/preview.jpg)<br>Prairie, `cargo run --example demo` |

## Documentation

| | |
|---|---|
| [Éditeur de cartes](docs/editeur.md) | outils, raccourcis, vos modèles, partir d'un lieu réel |
| [Ambiance](docs/ambiance.md) | lumière, nuit, météo, vent, ciel, couleurs : chaque réglage |
| [Style du terrain](docs/style.md) | comment la roche, le sol et les routes sont peints |
| [Fonctionnement interne](docs/interne.md) | pour modifier le plugin, tester, faire des captures |
| `cargo doc --open` | toute l'API Rust |

## Éditeur de cartes

![éditeur](docs/images/editor.jpg)

```
cargo run -p terrain_editor -- chemin/vers/mon_jeu/assets
```

Relief, sol, routes, plantes, arbres et objets, à la souris : voir le
[guide](docs/editeur.md). Dans le jeu, une ligne charge la carte :

```rust
commands.spawn(TerrainScene(asset_server.load("cartes/vallee.terrain")));
```

`assets/maps` contient cinq cartes : `example`, `arboretum`, `falaises`, et deux cols réels,
le Stelvio et le Galibier. **Un jeu qui utilise une carte de col doit créditer** © les
contributeurs d'OpenStreetMap ([détails](docs/editeur.md#partir-dun-lieu-réel)).

Une route se change en pont ou en tunnel depuis son panneau (« Sur le sol », « Pont »,
« Tunnel ») ; « Couper la route ici », sur un de ses points, n'en change qu'une partie.

## Cartes réelles et cartes écrites

| | |
|---|---|
| ![col du Galibier](docs/images/galibier.jpg) | ![aiguilles de craie](docs/images/falaises_aiguilles.jpg) |

* **Un lieu réel** : `tools/import_place.py` crée une carte à partir de la latitude et de la
  longitude d'un endroit. Relief, routes, bâtiments, ponts et tunnels viennent de données
  ouvertes ([guide](docs/editeur.md#partir-dun-lieu-réel)).

  ```
  python tools/import_place.py 45.0640 6.4075 --size 2500 2500 --name galibier
  ```

* **Une carte écrite en Python** : `tools/make_cliffs.py` sculpte la côte, les falaises, la
  plage, les aiguilles dans la mer et place les troupeaux, puis écrit `falaises.terrain`. Le
  modèle du mouton (`assets/props/sheep.glb`) est fabriqué par le même script. C'est un point
  de départ pour vos propres cartes : changez une hauteur ou une couleur, relancez, et
  retouchez le reste dans l'éditeur.

  ```
  python tools/make_cliffs.py
  ```

## Ambiances prêtes à l'emploi

| | |
|---|---|
| ![coquelicots](docs/images/poppies.jpg) | ![champ de bataille](docs/images/battlefield.jpg) |
| ![montagnes](docs/images/mountains.jpg) | ![îles](docs/images/islands.jpg) |

```rust
commands.spawn((AnimeTerrain::poppy_field(), AnimeTerrainStyle::poppies()));
commands.spawn((AnimeTerrain::battlefield(), AnimeTerrainStyle::battlefield()));
commands.spawn((AnimeTerrain::mountains(), AnimeTerrainStyle::alpine()));
commands.spawn((AnimeTerrain::islands(), AnimeTerrainStyle::coast()));
commands.spawn((AnimeTerrain::winter(), AnimeTerrainStyle::winter()));
```

Le ciel peint (dégradé, nuages, soleil) vient avec le terrain : `AnimeTerrainStyle::sky` est
la couleur du haut du ciel, `haze` celle de l'horizon et `clouds` la quantité de nuages, de 0 à 1.
Tous les styles et réglages en images : [ambiance](docs/ambiance.md). Les nuages passent aussi
en ombre sur le sol et les plantes. Pour garder votre propre ciel,
donnez à `sky` une opacité nulle.

Au-delà des bords de la carte, `AnimeTerrainStyle::horizon` peint un lointain éclairé par le
soleil du jeu : `Hills`, `Forest`, `Mountains`, `SnowyMountains`, `Islands` ou `None`.
`horizon_height` règle sa hauteur. Dans l'éditeur : **Ambiance > Lointain**.

## Nuit et météo

| | |
|---|---|
| ![nuit](docs/images/weather_lamps.jpg) | ![neige](docs/images/weather_snow.jpg) |
| ![orage](docs/images/weather_storm.jpg) | ![lune](docs/images/weather_moon.jpg) |

Sous l'horizon (`sun.y` < 0), la nuit tombe, la lune se lève avec les étoiles et les
lampadaires s'allument. `rain`, `snowfall`, `snow_cover`, `storm` et `gusts` (de 0 à 1) ajoutent la
pluie et ses flaques, la neige qui tombe, la neige au sol, les éclairs et les rafales qui
couchent l'herbe. Détails :
[ambiance](docs/ambiance.md#nuit-et-météo). Avant/après : [planche complète](docs/images/weather_before_after.jpg).

## Textures peintes

Coups de pinceau, roche, feuilles et nuages sont peints par le code au démarrage : aucun
fichier image à livrer. Vue de loin, la même peinture est agrandie, pour que les coups de
pinceau gardent à peu près leur taille à l'écran. Pour mettre les vôtres, remplacez les images de la ressource
`TerrainArt` (`paint`, `rock`, `leaves`, `clouds`, `horizons`) ; `src/art.rs` décrit leurs canaux.
`paint` sert aussi aux routes, et `rock` aux rochers : les canaux de `rock` ont changé, une image faite
pour une version précédente est à refaire. Les règles suivies sont dans [Style du terrain](docs/style.md).

## Utilisation

```toml
bevy_anime_terrain = { path = "../bevy_anime_terrain" }
```

```rust
use bevy::{core_pipeline::tonemapping::Tonemapping, prelude::*};
use bevy_anime_terrain::prelude::*;

fn setup(mut commands: Commands) {
    commands.spawn((
        AnimeTerrain {
            size: Vec2::new(80.0, 120.0),
            seed: 42,
            height: HeightSource::Hills { amplitude: 5.0, wavelength: 40.0 },
            grass: GrassSource::Paths { width: 2.5, spacing: 35.0 },
            ..default()
        },
        AnimeTerrainStyle::sunny(),
    ));
    // Les shaders donnent des couleurs finales : pas de courbe de tonemapping.
    // `StyledView` : halo et rayons de soleil. Sans lui, la caméra reste telle quelle.
    commands.spawn((
        Camera3d::default(),
        Tonemapping::Linear,
        StyledView::default(),
        Transform::from_xyz(0.0, 12.0, 25.0),
    ));
    // `StyledSun` : le style place et colore le soleil. Sans lui, il est à vous.
    commands.spawn((DirectionalLight { shadow_maps_enabled: true, ..default() }, StyledSun));
}
```

* **Relief** (`HeightSource`) : `Flat`, `Hills`, `Mountains`, `Islands`, `Battlefield`
  (cratères et tranchées), `Image` (heightmap), `Function`. `landforms` y pose des montagnes
  ou des plateaux, `cliffs` taille des falaises, `sculpt` garde les retouches à la main.
* **Eau** : `water_level` inonde les creux ; `sea` en fait une mer, avec vagues et écume.
* **Sol** (`surfaces`) : roche au-delà d'une pente, neige au-dessus d'une altitude, sable au
  bord de l'eau. `paint` garde ce qui est peint à la main.
* **Herbe** (`GrassSource`) : `Everywhere`, `Paths`, `Patches`, `Nowhere`, `Image`
  (masque), `Function`.
* **Plantes** (`layers`) : une liste de `ScatterLayer`, avec vos propres maillages
  via `PlantMesh::File` (un `.glb`) ou `PlantMesh::Custom`. `habitat` choisit le sol,
  `shading` l'éclairage.
* **Objets** (`props`) : des scènes `.glb` posées sur le sol, qu'elles suivent.
* **Style** (`AnimeTerrainStyle`) : couleurs, ombres, vent, brume. Modifiable à tout
  moment, sans reconstruction.
* **Autour de la carte** : `surroundings` prolonge le relief jusqu'à la brume. C'est un décor :
  `height_at` et `raycast` n'en savent rien. Pas sur une mer, ni sans `horizon`.
* **Lumière** : `sun` (direction et hauteur), `warmth`, `shade_light`, `backlight`, `glow`,
  `rays`. Changez `sun.y` petit à petit pour faire tomber le soir.
* **Rayons de soleil** (`light_shafts`) : des faisceaux qui descendent du soleil jusqu'à
  l'endroit choisi, `LightShaft::new(Vec2::new(10.0, -4.0))`, avec largeur, longueur,
  intensité et nombre de rayons. Ils suivent le soleil, brillent surtout à contre-jour,
  pâlissent sous les nuages et la pluie, et s'éteignent la nuit. Dans l'éditeur : outil 9.

  | | |
  |---|---|
  | ![arboretum](docs/images/sunbeams_arboretum.jpg)<br>Entre les arbres (`map -- arboretum`) | ![Stelvio](docs/images/sunbeams_stelvio.jpg)<br>Sur les vallées du Stelvio |

* **Prepass** : avec `DepthPrepass`, `NormalPrepass` ou `MotionVectorPrepass` sur la caméra,
  l'herbe, les fleurs et les arbres y sont dessinés, pour la SSAO et les autres effets qui
  les lisent. Pas avec `DeferredPrepass` : les plantes sont dessinées en forward.

Une fois le terrain construit, son entité reçoit un `TerrainData`, en coordonnées
locales au terrain :

```rust
let y = data.height_at(position.xz());          // poser un personnage
let hit = data.raycast(ray, 200.0);             // viser le sol
data.paint(position.xz(), 2.0, -1.0);           // creuser un chemin en jeu
```

Modifier `AnimeTerrain` ne recalcule que ce qui change. Ce qui est peint avec `data.paint`
est perdu dans les zones recalculées ; `paint` et `sculpt` de la recette, jamais.
`Image`, `Function` et `PlantMesh::Custom` n'existent que dans le code : une carte qui s'en
sert ne peut pas être enregistrée.

## Routes

![routes](docs/images/roads.jpg)

Une route se dessine morceau par morceau, comme avec un crayon. Le terrain est creusé ou
remblayé autour, et rien ne pousse dessus.

```rust
let mut routes = RoadNetwork::default();
let depart = RoadEnd::new(Vec2::new(-90.0, 0.0), Vec2::X, RoadProfile::country());

let [gauche, devant, droite] = routes
    .road(depart)
    .straight(30.0)                              // tout droit, en mètres
    .left(45.0, 25.0)                            // virage : degrés, rayon
    .right(45.0, 25.0)
    .roundabout(15.0, [-90.0, 0.0, 90.0]);       // rayon, angle de chaque sortie

routes.road(gauche).straight(40.0).dead_end(9.0);
routes.road(devant).connect(droite);             // relie deux sorties par une courbe

commands.spawn(AnimeTerrain { size: Vec2::splat(250.0), roads: routes, ..default() });
```

| Morceau | Effet |
|---|---|
| `straight`, `left`, `right`, `turn` | ligne droite, virages |
| `curve_to`, `connect` | courbe jusqu'à un point, ou jusqu'à une autre sortie |
| `crossroads` | carrefour : sorties à gauche, devant, à droite |
| `t_junction` | fin sur une autre route : gauche, droite |
| `side_road_left`, `side_road_right` | route secondaire : devant, puis le côté |
| `junction([...])` | n'importe quels angles (négatif à gauche, positif à droite) |
| `roundabout(rayon, [...])` | rond-point, avec un îlot planté |
| `dead_end(rayon)` | cul-de-sac avec aire de retournement |
| `stop` | fin provisoire, à reprendre avec `road` |
| `bridge(\|p\| ...)`, `tunnel(\|p\| ...)` | pont, tunnel : les morceaux dessinés dans la fonction |

* **Types de route** (`RoadProfile`) : `country`, `street` (trottoirs, passages piétons,
  lampadaires), `avenue` (4 voies), `lane` (une voie), ou vos propres valeurs. On en change
  à une sortie : `sortie.with_profile(RoadProfile::avenue())`.
* **Glissières de sécurité** (`guard_rails`) : `Drops` les pose tout seul du côté où le
  terrain descend fort, `Both` partout, `None` nulle part. `country` et `lane` ont `Drops`,
  `street` et `avenue` n'en ont pas. Elles s'arrêtent aux carrefours.
* Stops, cédez-le-passage et panneaux se placent tout seuls : la voie la plus droite
  d'un carrefour est prioritaire. `drive_on_left` et `hide_signs` sont sur `RoadNetwork`.
* **Ponts et tunnels** : `.bridge(|p| p.straight(60.0))`, `.tunnel(|p| p.straight(40.0).left(20.0, 120.0))`.
  La route y va d'un bout à l'autre en pente régulière, sans toucher au terrain : la vallée
  reste sous le pont, la montagne au-dessus du tunnel. Un pont a son tablier, ses piles et
  ses glissières. Une route sur l'eau devient un pont toute seule. Un tunnel commence là où
  la montagne couvre sa voûte : avant, la route arrive en tranchée jusqu'au portail. Dans un
  tunnel, `height_at` donne le dessus de la montagne. Démo : touche 0. Dans l'éditeur, une
  route entière devient pont ou tunnel (`PlanRoad::structure`) : coupez-la d'abord là où il
  commence et finit.

  | | | |
  |---|---|---|
  | ![pont](docs/images/bridge.jpg) | ![tunnel](docs/images/tunnel.jpg) | ![dans le tunnel](docs/images/tunnel_inside.jpg) |

* Une sortie inutilisée est refermée. Deux routes ne doivent se croiser qu'à un carrefour,
  sinon un avertissement s'affiche.
* Couleurs : `asphalt`, `asphalt_shadow`, `road_lines` et `sidewalk` du style.
* En jeu : `data.is_road(p)`, et `height_at` suit la route et les trottoirs.

## Grandes cartes

![prairie de 2 km](docs/images/large.jpg)

Il suffit d'augmenter `size`. Le terrain se construit en arrière-plan (l'ancien reste
affiché) et le sol lointain est simplifié. À chaque image, un compute shader place les
plantes proches de la caméra et ne garde que celles qu'elle peut voir : ni hors de
l'écran, ni derrière une colline. Le coût par image dépend donc de la distance de vue, pas de la carte.

* `TerrainQuality` : pour les petites cartes graphiques, voir juste après.
* `AnimeTerrainStyle::haze_range` : distance de vue. C'est le premier réglage à
  baisser si le jeu rame, et à augmenter pour voir plus loin.
* `ScatterLayer::max_distance`, `full_density_distance`, `min_density` : portée et
  densité de chaque plante ; `middle_mesh`, `far_mesh` : ses modèles simplifiés.
* **Sans saut de détail** : chaque plante passe au modèle simplifié à sa propre distance,
  tirée au hasard autour de `middle_from` et `far_from`, au lieu d'un carré entier d'un
  coup. Le sol, lui, se déforme en douceur vers sa version simplifiée (morph target de
  Bevy) avant d'en changer : le relief ne saute plus quand la caméra avance.
* `cell_size`, `map_texel` : finesse du sol et des bordures d'herbe. Les textures
  plafonnent à 8191 cases et 4096 texels de côté. Au-delà (environ 800 m pour les
  bordures d'une prairie, 4 km pour son relief), tout s'élargit au lieu d'échouer.
  Pour aller plus loin, posez plusieurs `AnimeTerrain` côte à côte, avec
  `HeightSource::Function` pour que les hauteurs se raccordent.

## Petites cartes graphiques

`TerrainQuality` est une ressource, à mettre dans les options du jeu. Elle change à tout moment, sans rien reconstruire :

```rust
app.insert_resource(TerrainQuality::LOW); // ou MEDIUM, ou HIGH (par défaut)
```

| | `LOW` | `MEDIUM` | `HIGH` |
|---|---|---|---|
| `resolution` : taille du dessin, agrandi ensuite en gardant les bords nets | 70 % | 85 % | 100 % |
| `plants` : distance où les plantes restent nombreuses et détaillées | 50 % | 75 % | 100 % |
| `plant_distance` : distance où elles disparaissent | 70 % | 100 % | 100 % |
| `glow` : halos et rayons | non | oui | oui |
| Temps par image, vue large de l'exemple `quarry` | 5,5 ms | 7,8 ms | 9,0 ms |

Mesuré en 1600×900 sur la puce Intel d'un Core Ultra 9 185H. Avec `LOW`, mettez aussi `Msaa::Sample2` sur la
caméra : 4,7 ms. `resolution` et `glow` ne concernent que les caméras avec `StyledView`, et l'interface garde sa taille.

Gardez `resolution: 1.0` avec la profondeur de champ, le flou de mouvement ou l'anti-crénelage temporel (TAA) de Bevy.

## Du tutoriel au plugin

| Blender | Ici |
|---|---|
| Masque en vertex color | texture lue par les shaders, modifiable par `paint` |
| Geometry Nodes | placement calculé par un compute shader (`cull.wesl`), rien n'est stocké |
| Transfert de normales depuis un maillage déplacé | normales calculées dans la même texture (`relief_size`, `relief_height`) |
| Shader to RGB + Color Ramp | `shaders/common.wesl` |
| Vent : vague lente + frémissement, qui teinte l'herbe | `wind_*` |
| Densité réduite avec la distance | `full_density_distance`, `min_density` |

## Créer ses arbres

![outil Arbres](docs/images/editor_trees.jpg)

L'outil **Arbres** de l'éditeur part d'un des 25 modèles (chêne, camphrier géant, érable rouge,
ginkgo, pin parasol, cyprès, jacaranda, cerisier, hortensia… [tous en images](docs/editeur.md#25-modèles)) et règle
sa silhouette, ses touffes et ses couleurs. L'aperçu montre les trois versions, fabriquées
à partir des mêmes réglages :

* **proche** : branches, et bouquets de feuilles peintes toujours tournés vers la caméra ;
* **moyen** : la même silhouette, avec deux à trois fois moins de triangles ;
* **loin** : une image 2D, deux triangles. Elle est prise automatiquement sous 24 angles, et
  le soleil du jeu l'éclaire.

Dans le code : `ScatterLayer::tree(TreeDesign { .. })`. Vos modèles `.glb` ont droit à la même
image : **Modèle de loin > Image 2D automatique**, ou `far_mesh: Some(PlantMesh::Picture)`.
`middle_from` et `far_from` règlent les distances.

Les arbres font de l'ombre au sol. C'est ce qui coûte le plus dans une forêt dense :
`ScatterLayer::shadows: Some(false)` (**Ombre au sol** dans l'éditeur) la retire.

## Modifier les plantes dans Blender

`blender/assets.blend` contient tous les modèles, pour les regarder ou les
retoucher. Pour régénérer les `.glb` et ce fichier depuis le script (ce qui écrase
les retouches faites à la main) :

```
blender --background --factory-startup --python blender/generate_assets.py
```

Pour une plante personnalisée : racine à l'origine, environ 1 m de haut, très peu de
triangles. L'UV.x choisit la couleur : 0 = herbe, 0,5 = `center` (cœur, fil de fer),
1 = `tints` (pétale, bois).

## Limites

* Les lampadaires n'éclairent que l'asphalte : ni trottoirs, ni herbe, ni objets.
* Au plus 16 bouches de tunnel ouvrent le sol d'un terrain.
* Dans le prepass, les vecteurs de mouvement des plantes ne suivent que la caméra, pas le vent.
* Pas de fenêtres éclairées la nuit.
* La pluie et la neige ne tombent que près de la caméra (une boîte d'environ 30 m) et
  passent à travers les toits.
* Demande une carte graphique avec compute shaders : pas de WebGL 2.
* Les rayons ne se voient que si le soleil est dans l'image, ou juste à côté.
* Seule la première `DirectionalLight` éclaire le terrain.
* L'herbe reçoit les ombres mais n'en projette pas (comme dans le tutoriel).
* Pas de collisions physiques : utilisez `height_at`.
