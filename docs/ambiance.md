# Régler l'ambiance

| | |
|---|---|
| ![midi](images/sun_noon.jpg)<br>Midi, `sun.y` = 62 | ![après-midi](images/sun_afternoon.jpg)<br>Après-midi, `sun.y` = 42 |
| ![heure dorée](images/sun_golden.jpg)<br>Heure dorée, `sun.y` = 17 | ![couchant](images/sun_sunset.jpg)<br>Couchant, `sun.y` = 7 |

Tout ce qui suit est dans `AnimeTerrainStyle`. On peut le changer à tout moment, en jeu
aussi : le terrain n'est pas reconstruit. Dans l'éditeur, c'est le panneau **Ambiance**, et
tout est enregistré avec la carte.

![panneau Ambiance](images/editor_style.jpg)

Partez d'un style tout fait et ne changez que le nécessaire :

```rust
AnimeTerrainStyle {
    sun: Vec2::new(-60.0, 17.0),
    clouds: 0.8,
    ..AnimeTerrainStyle::alpine()
}
```

Les huit styles, sur la même carte et à la même heure. Ils ne changent ni les arbres ni le
relief, seulement les couleurs, la brume, le ciel et le lointain :

| | |
|---|---|
| ![Prairie (par défaut)](images/style_meadow.jpg)<br>`meadow` : Prairie (par défaut) | ![Ensoleillé](images/style_sunny.jpg)<br>`sunny` : Ensoleillé |
| ![Automne](images/style_autumn.jpg)<br>`autumn` : Automne | ![Montagne](images/style_alpine.jpg)<br>`alpine` : Montagne |
| ![Côte](images/style_coast.jpg)<br>`coast` : Côte | ![Hiver](images/style_winter.jpg)<br>`winter` : Hiver |
| ![Coquelicots](images/style_poppies.jpg)<br>`poppies` : Coquelicots | ![Champ de bataille](images/style_battlefield.jpg)<br>`battlefield` : Champ de bataille |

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

## Nuit et météo

![avant / après](images/weather_before_after.jpg)

Avant à gauche, après à droite : la même vue de jour et de nuit, puis par beau temps, sous la pluie, sous l'orage et sous la neige.

| | |
|---|---|
| ![crépuscule](images/weather_dusk.jpg)<br>Crépuscule, `sun.y` = −2 | ![nuit](images/weather_night.jpg)<br>Nuit, `sun.y` = −20 |
| ![lune](images/weather_moon.jpg)<br>La lune et les étoiles | ![lampadaires](images/weather_lamps.jpg)<br>Lampadaires allumés |
| ![pluie](images/weather_rain.jpg)<br>`rain` = 0,8 | ![orage](images/weather_storm.jpg)<br>`rain` = 1, `storm` = 1 |
| ![neige](images/weather_snow.jpg)<br>`snowfall` = 0,7, `snow_cover` = 0,9 | ![nuit de neige](images/weather_night_snow.jpg)<br>La même, de nuit |

![du soleil à la lune](images/moonrise.jpg)
*`sun.y` = 3, −2, −4 et −10 : la lumière s'efface, puis revient de la lune, de l'autre côté.*

**La nuit** tombe quand `sun.y` passe sous 0. Tout bleuit et s'assombrit. Vers −3°, la
lune prend le relais du soleil, à l'opposé : la lumière directe s'efface entre 1° et −3°, puis
revient de la lune jusqu'à −7°, sans saut (`direct_light`). La lune se lève bas, puis monte
jusqu'à 38° à mesure que la nuit tombe, et le ciel se couvre d'étoiles. Les lampadaires des routes (`lamp_spacing`) s'allument et éclairent
l'asphalte sous eux. Les objets (glb) s'assombrissent eux aussi : la lumière ambiante de
votre caméra baisse, puis revient le jour.

| Champ | Au départ | Effet |
|---|---|---|
| `rain` | 0 | pluie : ciel gris, sol plus sombre, flaques avec ronds dans l'eau, asphalte mouillé qui reflète le ciel |
| `snowfall` | 0 | neige qui tombe, autour de la caméra |
| `snow_cover` | 0 | neige au sol, sur ce qui est tourné vers le ciel : sol, routes, haut des arbres, pointe des herbes |
| `storm` | 0 | orage : éclairs qui illuminent tout, avec un trait dans le ciel, et des rafales (`gusts`) qui couchent l'herbe et penchent la pluie |

Pluie, orage et neige qui tombe couvrent le ciel : les ombres du soleil s'effacent. La neige
au sol, seule, garde le ciel clair. Dans l'éditeur : **Ambiance > Météo** (Beau temps, Pluie,
Orage, Neige, puis un curseur par champ, et Rafales). Coût mesuré sur Stelvio : de 2,7 à 2,9 ms par image
quel que soit le temps, contre 2,8 ms par beau temps.

## Traces dans la neige

| Neige épaisse (`surfaces.snow_line`, ou peinte) | Fine couche (`snow_cover`) |
|---|---|
| ![traces](images/snow_tracks.jpg) | ![fine couche](images/snow_tracks_thin.jpg) |

`SnowTracker` se pose sur tout ce qui bouge. Rien ne se passe là où il n'y a pas de neige.

| Champ | `steps()` | Effet |
|---|---|---|
| `track` | `Steps` | `Steps { stride, foot, apart }` : des pas ; `Furrow { width }` : un sillon |
| `depth` | 0,2 | profondeur, en mètres (au plus 0,6 ; 0,12 dans une fine couche) |
| `powder` | 1 | poudre soulevée, 0 pour aucune |
| `height` | 0 | hauteur de l'origine quand l'objet touche le sol : le rayon, pour une boule |

`SnowTracks`, sur le terrain, sert au reste. Les points sont locaux au terrain :

```rust,ignore
tracks.press(p, 0.24, 0.16);                // un creux rond : rayon, profondeur
tracks.drag(from, to, 0.5, 0.2);            // un sillon : largeur, profondeur
tracks.puff(p, Vec3::Y * 2.0, 0.5);         // de la poudre : vitesse, quantité
let sunk = tracks.depth_at(p);              // pour enfoncer un personnage
```

Pour une boule ou un bonhomme de neige, `snowball_mesh(graine)` donne une boule tassée à la main
(1 m de rayon, à mettre à l'échelle) et `PackedSnowMaterial::new(style, data, &art)` la peint comme
la neige du sol : voir `examples/snow.rs`.

La neige qui tombe (`snowfall`) rebouche les traces : quatre minutes à fond pour les plus
profondes. Les couleurs sont celles du style, `snow` et `snow_shadow`. Les traces ne sont pas
enregistrées dans les fichiers `.terrain`.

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
| `gusts` | 0 | rafales : de longues bandes de vent qui traversent les champs deux fois plus vite que les vagues et couchent l'herbe, qui montre alors le dessous clair de ses brins. Les arbres ne font que bouger un peu plus. `storm` en amène aussi |

![rafales](images/gusts.gif)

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

| | |
|---|---|
| ![collines](images/horizon_hills.jpg)<br>`Hills` | ![forêts](images/horizon_forest.jpg)<br>`Forest` |
| ![montagnes](images/horizon_mountains.jpg)<br>`Mountains` | ![montagnes enneigées](images/horizon_snowy_mountains.jpg)<br>`SnowyMountains` |
| ![îles](images/horizon_islands.jpg)<br>`Islands` |  |

**Si le jeu rame**, baissez d'abord `haze_range` : c'est la distance de vue. Voyez aussi
[`TerrainQuality`](guide.md#petites-cartes-graphiques), qui ne touche pas à l'ambiance.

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
