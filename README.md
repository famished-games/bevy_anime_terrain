# bevy_anime_terrain

**Des paysages d'anime pour vos jeux [Bevy](https://bevyengine.org) 0.20** : herbe qui ondule, arbres
peints, falaises, mer, routes, nuit et météo. En quelques lignes de code, ou à la souris dans un
éditeur.

![Des falaises de craie, la plage et la mer](docs/images/films/falaises.webp)

*La carte `falaises`, livrée avec le plugin. Le point de départ du style :
[le tutoriel Blender de trungduyng](https://trungduyng.substack.com/p/anime-grass-tutorial-blender).*

## En mouvement

| | |
|---|---|
| ![Du jour à la nuit](docs/images/films/nuit.webp)<br>**[Du jour à la nuit](docs/guide.md#nuit-et-météo)** : un seul réglage, la hauteur du soleil. | ![Météo](docs/images/films/orage.webp)<br>**[Météo](docs/guide.md#nuit-et-météo)** : pluie, neige, éclairs, rafales. |
| ![Herbe et vent](docs/images/films/prairie.webp)<br>**[Herbe et vent](docs/guide.md#tous-les-réglages)** : des coups de pinceau qui ondulent, et des chemins. | ![Arbres](docs/images/films/arbres.webp)<br>**[Arbres](docs/guide.md#créer-ses-arbres)** : 25 modèles, à recolorer et à remodeler. |
| ![Îles et mer](docs/images/films/iles.webp)<br>**[Îles et mer](docs/guide.md#ambiances-prêtes-à-lemploi)** : vagues, écume et plages. | ![Traces dans la neige](docs/images/films/neige.webp)<br>**[Traces dans la neige](docs/guide.md#traces-dans-la-neige)** : des pas, des sillons, des boules qui grossissent. |
| ![Routes](docs/images/films/routes.webp)<br>**[Routes](docs/guide.md#routes)** : virages, carrefours, ronds-points, panneaux. | ![Ponts et tunnels](docs/images/films/pont.webp)<br>**[Ponts et tunnels](docs/guide.md#routes)** : par-dessus la vallée, sous la montagne. |

**[Le guide du terrain, partie par partie →](docs/guide.md)**

## Essayer

```
git clone https://github.com/famished-games/bevy_anime_terrain
cd bevy_anime_terrain
cargo run --release --example demo
cargo run --release --example snow      # marcher, sauter, lancer des boules de neige
```

Les cartes de `assets/maps`, avec une caméra qui tourne autour :

```
cargo run --release --example map                 # example
cargo run --release --example map -- arboretum    # un parc d'arbres, et des rayons de soleil
cargo run --release --example map -- stelvio      # le col du Stelvio, relief et routes réels
cargo run --release --example map -- galibier     # le col du Galibier et son tunnel
cargo run --release --example map -- falaises     # des falaises de craie, la mer, des moutons
```

Dans la démo :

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

## Dans votre jeu

```toml
bevy_anime_terrain = { git = "https://github.com/famished-games/bevy_anime_terrain" }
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

Une ligne change tout le décor :

| | |
|---|---|
| ![Coquelicots](docs/images/poppies.jpg)<br>`AnimeTerrain::poppy_field()`, `AnimeTerrainStyle::poppies()` | ![Champ de bataille](docs/images/battlefield.jpg)<br>`AnimeTerrain::battlefield()`, `AnimeTerrainStyle::battlefield()` |
| ![Montagnes](docs/images/mountains.jpg)<br>`AnimeTerrain::mountains()`, `AnimeTerrainStyle::alpine()` | ![Îles](docs/images/islands.jpg)<br>`AnimeTerrain::islands()`, `AnimeTerrainStyle::coast()` |

Le jeu interroge et modifie le terrain par `TerrainData` : poser un personnage (`height_at`), viser le sol
(`raycast`), creuser un chemin (`paint`). [Tous les réglages](docs/guide.md#tous-les-réglages).

## Dessiner sa carte à la souris

![L'éditeur de cartes](docs/images/editor.jpg)

```
cargo run -p terrain_editor -- chemin/vers/mon_jeu/assets
```

| | |
|---|---|
| ![Routes dans l'éditeur](docs/images/editor_roads.jpg)<br>Relief, sol et routes | ![Arbres dans l'éditeur](docs/images/editor_trees.jpg)<br>Arbres : silhouette, touffes, couleurs |

Dans le jeu, une ligne charge la carte :

```rust
commands.spawn(TerrainScene(asset_server.load("cartes/vallee.terrain")));
```

[Le guide de l'éditeur →](docs/editeur.md)

## Partir d'un lieu réel

![Le col du Stelvio, relief et routes réels](docs/images/films/stelvio.webp)

```
python tools/import_place.py 45.0640 6.4075 --size 2500 2500 --name galibier
```

Relief, routes, bâtiments, ponts et tunnels viennent de données ouvertes. **Un jeu qui utilise une carte
de col doit créditer** © les contributeurs d'OpenStreetMap
([détails](docs/editeur.md#partir-dun-lieu-réel)).

## Performances

Le terrain se construit en arrière-plan, et la carte graphique ne dessine que les plantes visibles : le
coût dépend de la distance de vue, pas de la taille de la carte. Sur la puce Intel d'un
Core Ultra 9 185H, en 1600×900, vue large de l'exemple `quarry` :

| `TerrainQuality` | `LOW` | `MEDIUM` | `HIGH` |
|---|---|---|---|
| Temps par image | 5,5 ms | 7,8 ms | 9,0 ms |

[Grandes cartes](docs/guide.md#grandes-cartes) ·
[petites cartes graphiques](docs/guide.md#petites-cartes-graphiques)

## Documentation

| | |
|---|---|
| [Guide du terrain](docs/guide.md) | chaque partie, avec son image et son code |
| [Ambiance](docs/ambiance.md) | lumière, nuit, météo, vent, ciel, couleurs : chaque réglage |
| [Éditeur de cartes](docs/editeur.md) | outils, raccourcis, vos modèles, partir d'un lieu réel |
| [Style du terrain](docs/style.md) | comment la roche, le sol et les routes sont peints |
| [Fonctionnement interne](docs/interne.md) | pour modifier le plugin, tester, faire des captures et des films |
| `cargo doc --open` | toute l'API Rust |

À savoir avant de commencer : il faut une carte graphique avec compute shaders (pas de WebGL 2), et le
plugin ne fournit pas de collisions physiques. [Toutes les limites](docs/guide.md#limites).
