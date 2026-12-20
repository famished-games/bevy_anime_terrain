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
| 5 Routes | un clic par point, cliquer-glisser pour tirer sa flèche, double-clic ou Entrée pour finir |
| 6 Plantes | glisser pour planter, Maj pour arracher |
| 7 Arbres | créer un arbre, puis le planter de la même façon |
| 8 Objets | cliquer pour poser, glisser pour orienter |

Caméra : clic droit pour tourner, clic milieu pour déplacer, molette pour zoomer, ZQSD ou
flèches. Annuler : Ctrl+Z. Rétablir : Ctrl+Y.

**Vues fixes.** Cliquez une face du cube, en haut à droite : la vue se met droite et sans
perspective. Glissez le cube pour tourner. Pavé numérique, comme dans Blender : 7 dessus,
1 face, 3 droite, Ctrl+1 et Ctrl+3 pour l'opposé, 5 perspective, 2 4 6 8 tourner, `.` cadrer.

**Déplacer sur un axe**, comme dans Blender, une fois un élément sélectionné :

| Touche | Effet |
|---|---|
| G | déplacer ; puis X, Y ou Z pour rester sur un axe (Z : la hauteur) |
| R, S | tourner, changer l'échelle |
| chiffres | valeur exacte : `G` `X` `5` `Entrée` avance de 5 m |
| Ctrl | par pas de 1 m, 5° ou 0,1 |
| clic ou Entrée, Échap ou clic droit | valider, abandonner |
| Maj+D, X | dupliquer et déplacer, effacer |

X, Y ou Z marche aussi pendant un glisser à la souris. Tant qu'un élément est sélectionné,
les lettres agissent sur lui : la caméra avance avec les flèches, ou avec ZQSD après Échap.
Les routes suivent le sol : elles n'ont pas de mouvement en Z.

**Flèches des routes**, comme les splines de SolidWorks. Chaque point d'une route
sélectionnée a une flèche : sa direction donne l'angle, sa longueur dit jusqu'où la route le
garde. Ctrl : pas de 15°. L'angle et la longueur se tapent aussi dans le panneau de droite,
où « Auto » rend la flèche au lissage automatique.

**Filtre de sélection**, comme dans KiCad, dans l'outil Sélection : cochez ce que la souris
peut prendre (routes, points, reliefs, bâtiments, ou un seul modèle). « seul » ne garde
que cette ligne, « Tout » remet tout.

**Voir ce qui se passe dessous.** F3 fait défiler les vues (Maj+F3 en arrière), comme le menu
« Vue » en haut : image avec ses triangles, triangles en couleur, orientation des faces,
niveaux de détail, lumière seule, shaders. Un panneau donne la légende, le nombre de
triangles et le temps de chaque étape sur la carte graphique ; F4 le garde dans la vue normale.
Dans votre jeu : changez la ressource `TerrainView`.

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

### Partir d'un lieu réel

`assets/maps/stelvio.terrain` est le col du Stelvio : 3,2 × 2,4 km de relief réel, la SS38
et ses lacets, les bâtiments du col et de Franzenshöhe à leur place. La hauteur 0 y est à
2200 m d'altitude. Pour l'ouvrir :

```sh
cargo run -p terrain_editor -- assets assets/maps/stelvio.terrain
```

`tools/import_place.py` l'a créée, et fait de même pour un autre endroit (Python seul
suffit, sans rien installer) :

```sh
python tools/import_place.py 46.5326 10.4655 --size 3200 2400 --name stelvio --base 2200 --pass-sign stelvio_sign
python tools/import_place.py 45.0640 6.4075 --size 2500 2500 --name galibier
```

Les deux nombres sont la latitude et la longitude du centre. Relancer la commande remplace
la carte du même nom, avec ce qui y a été changé à la main. Les bâtiments sont des modèles
simplifiés (`blender/generate_alpine.py`), choisis selon la taille au sol ; la roche, la
neige et les sapins sont répartis selon l'altitude, pas relevés sur place.

Les données ne viennent pas de Google Maps, dont les conditions interdisent de les
extraire, mais de sources ouvertes :

- routes et bâtiments : © les contributeurs d'[OpenStreetMap](https://www.openstreetmap.org/copyright),
  licence ODbL. **Un jeu qui utilise la carte doit afficher ce crédit** ;
- relief : relevé laser de la [province de Bolzano](https://data.civis.bz.it) (CC0), et
  ailleurs les [Terrain Tiles](https://registry.opendata.aws/terrain-tiles/) d'AWS, moins
  précises, dont les sources sont [à créditer](https://github.com/tilezen/joerd/blob/master/docs/attribution.md).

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

Le ciel peint (dégradé, nuages, soleil) vient avec le terrain : `AnimeTerrainStyle::sky` est
la couleur du haut du ciel, `haze` celle de l'horizon et `clouds` la quantité de nuages, de 0 à 1.
Les nuages passent aussi en ombre sur le sol et les plantes. Pour garder votre propre ciel,
donnez à `sky` une opacité nulle.

Au-delà des bords de la carte, `AnimeTerrainStyle::horizon` peint un lointain éclairé par le
soleil du jeu : `Hills`, `Forest`, `Mountains`, `SnowyMountains`, `Islands` ou `None`.
`horizon_height` règle sa hauteur. Dans l'éditeur : **Ambiance > Lointain**.

## Textures peintes

Coups de pinceau, roche, feuilles et nuages sont peints par le code au démarrage : aucun
fichier image à livrer. Vue de loin, la même peinture est agrandie, pour que les coups de
pinceau gardent à peu près leur taille à l'écran. Pour mettre les vôtres, remplacez les images de la ressource
`TerrainArt` (`paint`, `rock`, `leaves`, `clouds`, `horizons`) ; `src/art.rs` décrit leurs canaux.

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
* **Glissières de sécurité** (`guard_rails`) : `Drops` les pose tout seul du côté où le
  terrain descend fort, `Both` partout, `None` nulle part. `country` et `lane` ont `Drops`,
  `street` et `avenue` n'en ont pas. Elles s'arrêtent aux carrefours.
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

## Créer ses arbres

L'outil **Arbres** de l'éditeur part d'un modèle (chêne, bouleau, sapin, cerisier…) et règle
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

* Pas de ponts ni de tunnels : sur l'eau, une route passe sur une digue.
* Les lampadaires n'éclairent pas.
* Demande une carte graphique avec compute shaders : pas de WebGL 2.
* Seule la première `DirectionalLight` éclaire le terrain.
* L'herbe reçoit les ombres mais n'en projette pas (comme dans le tutoriel).
* Elle est absente du depth prepass, donc des effets qui en dépendent (SSAO…).
* Pas de collisions physiques : utilisez `height_at`.
