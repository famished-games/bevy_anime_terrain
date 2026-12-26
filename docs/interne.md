# Comment ça marche

Pour modifier le plugin lui-même. Pour s'en servir, le [README](../README.md) suffit.

## Le principe

`AnimeTerrain` est une **recette**. Elle est évaluée point par point, toujours dans le même
ordre (`src/site.rs`) : relief, reliefs posés, falaises, sculpture, routes, puis sol et
plantes. Chaque point se calcule seul : c'est ce qui permet de ne refaire que la zone
touchée quand la recette change (`src/generate.rs`).

`AnimeTerrainStyle` ne touche qu'aux shaders : il change sans rien reconstruire.

Niveaux de détail : le sol est découpé en carreaux, chacun d'autant plus grossier qu'il est
loin (`ground.rs`). Chaque maillage porte en morph target sa version deux fois plus
grossière, coupée en mêmes triangles, et s'y déforme avant d'en changer : aucun saut, dans
un sens comme dans l'autre. Pour les plantes, `plants.rs` donne à chaque groupe de 64 les
modèles qu'il peut prendre ; `cull.wesl` choisit pour chaque plante, avec une distance de
changement décalée au hasard (`FADE`).

Unités : mètres. Le nord est −Z, l'est +X.

## Où trouver quoi

| Fichiers | Rôle |
|---|---|
| `lib.rs` | le plugin, les modules, ce qui est public |
| `recipe.rs` | la recette (`AnimeTerrain`), ses valeurs toutes faites, hauteur et herbe |
| `layers.rs` | couches de plantes : maillages, milieux, ombrage |
| `site.rs`, `landforms.rs`, `noise.rs` | hauteur et nature de chaque point |
| `generate.rs` | construction en arrière-plan, mise à jour par zone |
| `data.rs` | `TerrainData` : questions posées par le jeu, peinture |
| `edits.rs` | retouches à la main, sur leur propre grille |
| `file.rs`, `repair.rs` | fichiers `.terrain`, et remise en état d'une recette abîmée |
| `roads.rs`, `road_plan.rs`, `road_mesh.rs` | routes : tracé, points modifiables, maillages |
| `roads/profile.rs`, `roads/network.rs` | profil en travers, réseau dessiné au stylo |
| `roads/map.rs`, `roads/fit.rs`, `roads/places.rs` | routes posées sur le sol : grille, hauteurs, ponts sur l'eau, bouches de tunnel, carrefours |
| `roads/tests.rs` | tests des routes |
| `shafts.rs`, `shaders/shafts.wesl` | rayons de soleil posés à la main |
| `structures.rs` | ponts et tunnels : tablier, piles, voûte, portails |
| `ground.rs`, `surroundings.rs` | maillage du sol, et du décor autour de la carte |
| `plants.rs`, `cull.rs` | plantes : réglages, puis tri et dessin par la carte graphique |
| `trees.rs`, `pictures.rs` | arbres fabriqués, et leur image 2D de loin |
| `snow.rs`, `shaders/powder.wesl` | traces dans la neige (gardées par carrés de 2,56 m, une texture qui suit la caméra) et poudre |
| `packed_snow.rs`, `shaders/packed_snow.wesl` | boules de neige : forme et matière |
| `quality.rs`, `shaders/enlarge.wesl` | qualité : plantes moins nombreuses, image dessinée plus petite puis agrandie |
| `broad.rs` | la forme générale du relief, que suivent les pierres peintes sur les falaises |
| `style.rs`, `light.rs`, `material.rs` | ambiance, soleil, paramètres envoyés aux shaders |
| `art.rs`, `horizon.rs`, `sky.rs` | textures peintes par le code, lointain, ciel |
| `inspect.rs` | vues de contrôle (F3 dans l'éditeur) |
| `editor/src/` | l'éditeur. Il ne fait que modifier la recette |
| `editor/src/tools.rs`, `tools/` | outils : souris (`mouse.rs`), sculpture, sélection, raccourcis (`keys.rs`) |
| `editor/src/ui.rs`, `ui/` | panneaux : un fichier par panneau, plus `widgets.rs`, `names.rs`, `presets.rs` |

| Shader | Rôle |
|---|---|
| `common.wesl` | couleurs, lumière, vent et brume, communs à tous |
| `ground.wesl`, `road.wesl`, `sky.wesl` | sol, routes, ciel |
| `strokes.wesl` | coups de pinceau et tons plats, communs au sol et aux routes |
| `cull.wesl` | place les plantes et garde celles qui se voient |
| `plant_field.wesl`, `plant.wesl`, `plant_shadow.wesl` | réglages, dessin et ombres des plantes |
| `rays.wesl` | rayons de soleil |
| `inspect.wesl`, `inspect_mesh.wesl` | vues de contrôle |

## À garder d'accord

Certaines choses sont écrites deux fois. Changer l'une sans l'autre donne des images fausses,
souvent sans erreur. Les tests de `src/mirrors.rs` relisent les deux côtés des structures et
des valeurs de `TerrainView` : ils échouent si l'un change sans l'autre. Restent à surveiller
à la main les tons du feuillage. La liste :

* `Style` dans `common.wesl` et `StyleUniform` dans `material.rs` ;
* `LayerUniform` dans `material.rs` et sa copie dans `plant_field.wesl` ;
* `Job` dans `plants.rs` et `cull.wesl` ;
* `FieldUniform` dans `cull.rs` et `Field` dans `plant_field.wesl` ;
* `RoadUniform`, `StyledView`, `Enlarged`, `InspectUniform`, `PortalUniform` et leurs shaders ;
* les tons du feuillage : `leaf_color` dans `common.wesl` et `draw_plant` dans `pictures.rs`,
  sinon un arbre change de couleur en devenant une image. Les plantes de `bevy_garden` se
  servent aussi de `leaf_color`, et `bevy_garden/blender/look.py` les imite dans Blender ;
* `DEEPEST`, `HIGHEST` et la taille de la fenêtre dans `snow.rs`, et leurs copies dans `ground.wesl` ;
* `rise` dans `broad.rs` et `rise_of` dans `ground.wesl` ;
* la pierre des rochers (`plant.wesl`) et celle des falaises (`ground.wesl`) ;
* les valeurs de `TerrainView` et leurs couleurs : `inspect.rs` et `inspect.wesl`.

**Deux matières pour le sol.** Un shader qui contient `discard` est calculé aussi pour ce qui est caché. Seuls
les carreaux proches d'un tunnel ont donc celui qui peut s'ouvrir (`MOUTHS` dans `ground.wesl`, `ground_of`
dans `generate.rs`). Toute modification du style doit toucher les deux.

**Les jupes.** Le bord de chaque carreau descend assez bas pour rejoindre son voisin, même sur une falaise
(`lowest_beside` dans `ground.rs`) : sinon le ciel se voit entre les deux.

Les shaders sont inclus dans le programme. Pour essayer un changement sans recompiler, lancez un exemple avec
`SHADERS=src/shaders` (voir plus bas).

Un nouveau réglage enregistré doit avoir une valeur par défaut, pour que les anciennes
cartes s'ouvrent encore.

## Tests

La CI (`.github/workflows/ci.yml`) lance les trois commandes à chaque push.

`src/state_tests.rs` fait tourner le plugin entier dans une vraie app, sans fenêtre ni carte
graphique, et vérifie l'état du monde : ce qu'un terrain crée, que reconstruire, changer le
style ou supprimer le terrain ne laisse ni entité ni asset en trop, que déplacer un objet ou
un rayon ne reconstruit rien, et que les cartes fournies s'ouvrent. Avant `update`, il faut
`app.finish()` et `app.cleanup()`, sans quoi les fichiers glTF ne se chargent jamais.

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
cargo fmt --all --check
```

Une partie des tests fabrique des terrains et des retouches au hasard : rien ne doit planter,
et modifier une zone doit donner le même résultat que tout reconstruire. Pour chercher plus
loin, ou rejouer un seul cas :

```sh
FUZZ=2000 cargo test --release fuzz
FUZZ_ONLY=12 cargo test --release fuzz
```

## Voir le résultat

Les tests ne jugent pas une image. Ces variables donnent des captures sans toucher à la
souris (syntaxe de bash) :

```sh
# Tous les sols côte à côte, sous dix angles : pour juger une texture.
SHOT=carriere.png cargo run --release --example quarry

# Une scène de la démo (0 à 9), vue depuis un point, vers un autre.
SCENE=6 VIEW="250,260,420,0,60,0" SHOT=montagnes.png cargo run --example demo

# Une carte de assets/maps, vue d'un point vers un autre.
VIEW="-112 5 70 -170 22 -150" SHOT=falaises.png cargo run --release --example map -- falaises

# Un film : 20 images numérotées par seconde. La caméra va d'une vue à l'autre, le soleil vers SUN_END.
FILM=nuit SECONDS=8 SIZE=960x540 SUN="-60 40" SUN_END="-60 -25" cargo run --release --example map

# L'éditeur, piloté par un fichier de commandes décrites dans editor/src/script.rs.
SCRIPT=etapes.txt cargo run -p terrain_editor --features script -- assets assets/maps/example.terrain
```

`SIDE` choisit la taille de la carte de la démo, en mètres. Les autres variables, communes aux trois exemples, sont
décrites en haut de `examples/common/mod.rs` : taille de l'image (`SIZE`), soleil, météo, qualité (`QUALITY=low`),
temps de la carte graphique (`TIMES=1`), shaders relus à chaque enregistrement (`WATCH=1`). Dans un script de l'éditeur, `gpu nom` écrit le temps passé
par la carte graphique à chaque étape.

Les images de cette documentation viennent de là.
