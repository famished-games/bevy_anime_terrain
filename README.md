# bevy_anime_terrain

Plugin Bevy 0.20 pour générer des terrains d'herbe au style anime, d'après le
[tutoriel Blender de trungduyng](https://trungduyng.substack.com/p/anime-grass-tutorial-blender).

![aperçu](docs/preview.png)

```
cargo run --example demo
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

## Éditeur de cartes

![éditeur](docs/editor.png)

```
cargo run -p terrain_editor -- chemin/vers/mon_jeu/assets
```

Le dossier `assets` de votre jeu est facultatif (sinon, celui du dossier courant). Une carte
`.terrain` peut être ajoutée pour l'ouvrir directement.

| Outil | Geste |
|---|---|
| 1 Sélection | cliquer, glisser pour déplacer, Suppr, Ctrl+D pour dupliquer, F pour cadrer |
| 2 Sculpter | glisser ; Maj inverse, Ctrl lisse |
| 3 Reliefs | glisser depuis le centre : colline, montagne, plateau, cuvette |
| 4 Sol | peindre herbe, terre, roche, neige ou sable ; Maj rend le sol au relief |
| 5 Routes | un clic par point, double-clic ou Entrée pour finir |
| 6 Plantes | glisser pour planter, Maj pour arracher |
| 7 Objets | cliquer pour poser, glisser pour orienter |

Caméra : clic droit pour tourner, clic milieu pour déplacer, molette pour zoomer, ZQSD ou
flèches. Annuler : Ctrl+Z. Rétablir : Ctrl+Y.

**Rien n'est figé.** Une carte est une recette, appliquée toujours dans le même ordre :
relief de base, reliefs posés, falaises, sculpture, routes, sol, plantes, objets. Déplacez
une route : l'ancien terrain se referme, le nouveau se creuse, et vos retouches restent.
Seules les zones touchées sont recalculées.

Dans le jeu, une ligne suffit :

```rust
commands.spawn(TerrainScene(asset_server.load("cartes/vallee.terrain")));
```

### Ajouter vos modèles

Copiez un `.glb` n'importe où dans `assets` (ou bouton « Importer… »). Il apparaît aussitôt :

* dans **Objets**, pour le poser à la main (maison, clôture) ;
* dans **Plantes > Ajouter**, pour en semer des milliers (fougère, buisson).

Pour une plante, chaque matériau garde sa couleur, sauf ceux nommés `grass`, `center` et
`tint`, qui prennent les couleurs réglables de la plante. Racine à l'origine, très peu de
triangles. `blender/generate_samples.py` crée les exemples de `assets`.

## Ambiances prêtes à l'emploi

| | |
|---|---|
| ![coquelicots](docs/poppies.png) | ![champ de bataille](docs/battlefield.png) |
| ![montagnes](docs/mountains.png) | ![îles](docs/islands.png) |

```rust
commands.spawn((AnimeTerrain::poppy_field(), AnimeTerrainStyle::poppies()));
commands.spawn((AnimeTerrain::battlefield(), AnimeTerrainStyle::battlefield()));
commands.spawn((AnimeTerrain::mountains(), AnimeTerrainStyle::alpine()));
commands.spawn((AnimeTerrain::islands(), AnimeTerrainStyle::coast()));
commands.spawn((AnimeTerrain::winter(), AnimeTerrainStyle::winter()));
```

Pour le ciel, donnez à `ClearColor` la couleur `haze` du style.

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
    commands.spawn((Camera3d::default(), Tonemapping::Linear, Transform::from_xyz(0.0, 12.0, 25.0)));
    commands.spawn((DirectionalLight::default(), Transform::from_xyz(-6.0, 6.0, 3.0).looking_at(Vec3::ZERO, Vec3::Y)));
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

![routes](docs/roads.png)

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

* **Types de route** (`RoadProfile`) : `country`, `street` (trottoirs, passages piétons,
  lampadaires), `avenue` (4 voies), `lane` (une voie), ou vos propres valeurs. On en change
  à une sortie : `sortie.with_profile(RoadProfile::avenue())`.
* Stops, cédez-le-passage et panneaux se placent tout seuls : la voie la plus droite
  d'un carrefour est prioritaire. `drive_on_left` et `hide_signs` sont sur `RoadNetwork`.
* Une sortie inutilisée est refermée. Deux routes ne doivent se croiser qu'à un carrefour,
  sinon un avertissement s'affiche.
* Couleurs : `asphalt`, `asphalt_shadow`, `road_lines` et `sidewalk` du style.
* En jeu : `data.is_road(p)`, et `height_at` suit la route et les trottoirs.

## Grandes cartes

![prairie de 2 km](docs/large.png)

Il suffit d'augmenter `size`. Le terrain se construit en arrière-plan (l'ancien reste
affiché) et le sol lointain est simplifié. À chaque image, un compute shader place les
plantes proches de la caméra et ne garde que celles qu'elle peut voir : ni hors de
l'écran, ni derrière une colline. Le coût par image dépend donc de la distance de vue, pas de la carte.

* `AnimeTerrainStyle::haze_range` : distance de vue. C'est le premier réglage à
  baisser si le jeu rame, et à augmenter pour voir plus loin.
* `ScatterLayer::max_distance`, `full_density_distance`, `min_density` : portée et
  densité de chaque plante ; `middle_mesh`, `far_mesh` : ses modèles simplifiés.
* `cell_size`, `map_texel` : finesse du sol et des bordures d'herbe. Les textures
  plafonnent à 8191 cases et 4096 texels de côté. Au-delà (environ 800 m pour les
  bordures d'une prairie, 4 km pour son relief), tout s'élargit au lieu d'échouer.
  Pour aller plus loin, posez plusieurs `AnimeTerrain` côte à côte, avec
  `HeightSource::Function` pour que les hauteurs se raccordent.

## Du tutoriel au plugin

| Blender | Ici |
|---|---|
| Masque en vertex color | texture lue par les shaders, modifiable par `paint` |
| Geometry Nodes | placement calculé par un compute shader (`cull.wesl`), rien n'est stocké |
| Transfert de normales depuis un maillage déplacé | normales calculées dans la même texture (`relief_size`, `relief_height`) |
| Shader to RGB + Color Ramp | `shaders/common.wesl` |
| Vent : vague lente + frémissement, qui teinte l'herbe | `wind_*` |
| Densité réduite avec la distance | `full_density_distance`, `min_density` |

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

* Pas de ponts ni de tunnels : sur l'eau, une route passe sur une digue.
* Les lampadaires n'éclairent pas.
* Demande une carte graphique avec compute shaders : pas de WebGL 2.
* Seule la première `DirectionalLight` éclaire le terrain.
* L'herbe reçoit les ombres mais n'en projette pas (comme dans le tutoriel).
* Elle est absente du depth prepass, donc des effets qui en dépendent (SSAO…).
* Pas de collisions physiques : utilisez `height_at`.
