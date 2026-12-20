# Comment ça marche

Pour modifier le plugin lui-même. Pour s'en servir, le [README](../README.md) suffit.

## Le principe

`AnimeTerrain` est une **recette**. Elle est évaluée point par point, toujours dans le même
ordre (`src/site.rs`) : relief, reliefs posés, falaises, sculpture, routes, puis sol et
plantes. Chaque point se calcule seul : c'est ce qui permet de ne refaire que la zone
touchée quand la recette change (`src/generate.rs`).

`AnimeTerrainStyle` ne touche qu'aux shaders : il change sans rien reconstruire.

Unités : mètres. Le nord est −Z, l'est +X.

## Où trouver quoi

| Fichiers | Rôle |
|---|---|
| `lib.rs` | la recette et ses valeurs toutes faites, le plugin |
| `site.rs`, `landforms.rs`, `noise.rs` | hauteur et nature de chaque point |
| `generate.rs` | construction en arrière-plan, mise à jour par zone |
| `data.rs` | `TerrainData` : questions posées par le jeu, peinture |
| `edits.rs` | retouches à la main, sur leur propre grille |
| `file.rs`, `repair.rs` | fichiers `.terrain`, et remise en état d'une recette abîmée |
| `roads.rs`, `road_plan.rs`, `road_mesh.rs` | routes : tracé, points modifiables, maillages |
| `ground.rs`, `surroundings.rs` | maillage du sol, et du décor autour de la carte |
| `plants.rs`, `cull.rs` | plantes : réglages, puis tri et dessin par la carte graphique |
| `trees.rs`, `pictures.rs` | arbres fabriqués, et leur image 2D de loin |
| `style.rs`, `light.rs`, `material.rs` | ambiance, soleil, paramètres envoyés aux shaders |
| `art.rs`, `horizon.rs`, `sky.rs` | textures peintes par le code, lointain, ciel |
| `inspect.rs` | vues de contrôle (F3 dans l'éditeur) |
| `editor/src/` | l'éditeur. Il ne fait que modifier la recette |

| Shader | Rôle |
|---|---|
| `common.wesl` | couleurs, lumière, vent et brume, communs à tous |
| `ground.wesl`, `road.wesl`, `sky.wesl` | sol, routes, ciel |
| `cull.wesl` | place les plantes et garde celles qui se voient |
| `plant_field.wesl`, `plant.wesl`, `plant_shadow.wesl` | réglages, dessin et ombres des plantes |
| `rays.wesl` | rayons de soleil |
| `inspect.wesl`, `inspect_mesh.wesl` | vues de contrôle |

## À garder d'accord

Certaines choses sont écrites deux fois. Changer l'une sans l'autre donne des images fausses,
souvent sans erreur :

* `Style` dans `common.wesl` et `StyleUniform` dans `material.rs` ;
* `LayerUniform` dans `material.rs` et sa copie dans `plant_field.wesl` ;
* `Job` dans `plants.rs` et `cull.wesl` ;
* les tons du feuillage : `foliage` dans `plant.wesl` et `draw_plant` dans `pictures.rs`,
  sinon un arbre change de couleur en devenant une image ;
* les valeurs de `TerrainView` et leurs couleurs : `inspect.rs` et `inspect.wesl`.

Les shaders sont inclus dans le programme : il faut recompiler après chaque changement.

Un nouveau réglage enregistré doit avoir une valeur par défaut, pour que les anciennes
cartes s'ouvrent encore.

## Tests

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
# Une scène de la démo (0 à 8), vue depuis un point, vers un autre.
SCENE=6 VIEW="250,260,420,0,60,0" SHOT=montagnes.png cargo run --example demo

# L'éditeur, piloté par un fichier de commandes décrites dans editor/src/script.rs.
SCRIPT=etapes.txt cargo run -p terrain_editor --features script -- assets assets/maps/example.terrain
```

`SIZE` choisit la taille de la carte de la démo, en mètres. Avec `SHOT`, la démo affiche aussi
le nombre d'images par seconde. Dans un script de l'éditeur, `gpu nom` écrit le temps passé
par la carte graphique à chaque étape.

Les images de cette documentation viennent de là.
