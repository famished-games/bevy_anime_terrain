# Régler l'ambiance

| Après-midi (`sun.y` = 42) | Heure dorée (`sun.y` = 17) |
|---|---|
| ![après-midi](trees.jpg) | ![heure dorée](golden.jpg) |

Tout ce qui suit est dans `AnimeTerrainStyle`. On peut le changer à tout moment, en jeu
aussi : le terrain n'est pas reconstruit. Dans l'éditeur, c'est le panneau **Ambiance**, et
tout est enregistré avec la carte.

Partez d'un style tout fait et ne changez que le nécessaire :

```rust
AnimeTerrainStyle {
    sun: Vec2::new(-60.0, 17.0),
    clouds: 0.8,
    ..AnimeTerrainStyle::alpine()
}
```

| Style | Dans l'éditeur |
|---|---|
| `meadow` | Prairie (par défaut) |
| `sunny` | Ensoleillé |
| `autumn` | Automne |
| `alpine` | Montagne |
| `coast` | Côte |
| `winter` | Hiver |
| `poppies` | Coquelicots |
| `battlefield` | Champ de bataille |

Les valeurs « au départ » ci-dessous sont celles de `meadow`.

## Lumière

Deux composants la branchent sur votre scène :

* `StyledSun`, sur la `DirectionalLight` : le style place le soleil et le colore ;
* `StyledView`, sur la caméra : halo et rayons de soleil.

Sans eux, votre lumière et votre caméra restent telles quelles.

| Champ | Au départ | Effet |
|---|---|---|
| `sun` | `(-60, 42)` | en degrés : direction, puis hauteur au-dessus de l'horizon |
| `warmth` | 1 | à quel point la lumière dore quand le soleil descend. 0 : toujours blanche |
| `shade_light` | 0,5 | lumière du ciel dans les ombres. 0 : aplats sombres |
| `backlight` | 0,6 | soleil à travers l'herbe et les feuilles, vu à contre-jour |
| `glow` | 0,4 | halo autour de ce qui brille (`StyledView`) |
| `rays` | 0,6 | rayons de soleil (`StyledView`), quand le soleil est dans l'image |

Les boutons de l'éditeur ne changent que la hauteur : Midi 62°, Après-midi 42°, Heure
dorée 17°, Couchant 7°. Pour faire tomber le soir en jeu :

```rust
fn soir(time: Res<Time>, mut styles: Query<&mut AnimeTerrainStyle>) {
    for mut style in &mut styles {
        style.sun.y = (style.sun.y - time.delta_secs() * 0.2).max(7.0);
    }
}
```

## Ombres dessinées

| Champ | Au départ | Effet |
|---|---|---|
| `shadow_threshold` | 0,42 | où la lumière devient ombre. Un sol plat vaut toujours 0,5 |
| `highlight_threshold` | 0,68 | où la lumière devient éclat |
| `softness` | 0,07 | largeur des deux passages. 0 : bord net |
| `brush` | 0,16 | irrégularité du bord, comme des coups de pinceau |
| `root_darkening` | 0,22 | pied des brins plus sombre que la pointe |
| `wetness` | 0 | reflets du ciel sur la terre : 0 sable sec, 1 boue |

## Vent

| Champ | Au départ | Effet |
|---|---|---|
| `wind_direction` | `(1, 0.35)` | où va le vent, en X et Z |
| `wind_strength` | 0,45 | penché des pointes, par rapport à la hauteur du brin |
| `wind_speed` | 5 | vitesse des vagues, en m/s |
| `wind_wavelength` | 11 | longueur d'une vague, en mètres |
| `wind_flutter` | 0,07 | petit tremblement rapide de chaque touffe |
| `wind_shade` | 0,22 | assombrissement de l'herbe au passage d'une vague |

## Ciel, brume et lointain

| Champ | Au départ | Effet |
|---|---|---|
| `sky` | bleu | couleur du haut du ciel. Transparent : pas de ciel, le vôtre se voit |
| `haze` | bleu pâle | couleur de l'horizon et de la brume |
| `haze_range` | `(60, 260)` | distances, en mètres, où la brume commence et cache tout |
| `clouds` | 0,5 | quantité de nuages, de 0 à 1. Leurs ombres passent sur le sol |
| `horizon` | `Hills` | lointain peint : `Hills`, `Forest`, `Mountains`, `SnowyMountains`, `Islands`, `None` |
| `horizon_height` | 1 | hauteur du lointain |
| `surroundings` | `true` | prolonge le terrain au-delà de la carte |

**Si le jeu rame**, baissez d'abord `haze_range` : c'est la distance de vue.

**Autour de la carte.** Avec `surroundings`, le bord continue en collines jusqu'à la brume.
C'est un décor : on n'y roule pas, rien n'y est posé, `height_at` et `raycast` l'ignorent.
Il est masqué si `horizon` vaut `None` ou si `sky` est transparent, et une carte avec une
mer est entourée d'eau à la place.

## Couleurs

Toutes sont des `Color`. Celles entre crochets vont par deux et se mélangent.

| Sol | Champs |
|---|---|
| Herbe | `grass: [_, _]`, `grass_shadow`, `grass_highlight` |
| Terre | `dirt: [_, _]`, `dirt_shadow` |
| Roche | `rock: [_, _]`, `rock_shadow` |
| Neige, sable | `snow`, `snow_shadow`, `sand`, `sand_shadow` |
| Eau | `water`, `shallow_water`, `foam` |
| Routes | `asphalt`, `asphalt_shadow`, `road_lines`, `sidewalk` |

Les shaders donnent des couleurs finales : gardez `Tonemapping::Linear` sur la caméra, sinon
elles pâlissent.
