//! Maps, styles, road profiles and plant layers to start from.

use super::*;

type Template = (&'static str, &'static str, f32, fn() -> Map);

/// A name on a button, and what it makes.
pub(super) type Preset<T> = (&'static str, fn() -> T);

fn map(terrain: AnimeTerrain, style: AnimeTerrainStyle) -> Map {
    Map { terrain, style }
}

/// Name, description and usual size of the maps to start from.
pub(super) const TEMPLATES: [Template; 7] = [
    (
        "Plaine vide",
        "Un sol plat couvert d'herbe, pour tout modeler soi-même.",
        200.0,
        || {
            map(
                AnimeTerrain {
                    height: HeightSource::Flat,
                    grass: GrassSource::Everywhere,
                    surfaces: SurfaceRules {
                        rock_slope: Some(0.8),
                        ..default()
                    },
                    ..default()
                },
                AnimeTerrainStyle::meadow(),
            )
        },
    ),
    (
        "Prairie",
        "Collines douces, chemins de terre et fleurs.",
        200.0,
        || map(AnimeTerrain::default(), AnimeTerrainStyle::meadow()),
    ),
    (
        "Montagnes",
        "Crêtes, falaises, sommets enneigés et sapins.",
        600.0,
        || map(AnimeTerrain::mountains(), AnimeTerrainStyle::alpine()),
    ),
    ("Îles", "Mer, plages et falaises.", 500.0, || {
        map(AnimeTerrain::islands(), AnimeTerrainStyle::coast())
    }),
    ("Hiver", "Collines sous la neige.", 300.0, || {
        map(AnimeTerrain::winter(), AnimeTerrainStyle::winter())
    }),
    ("Coquelicots", "Une mer de fleurs rouges.", 200.0, || {
        map(AnimeTerrain::poppy_field(), AnimeTerrainStyle::poppies())
    }),
    (
        "Champ de bataille",
        "Boue, cratères, tranchées et barbelés.",
        200.0,
        || {
            map(
                AnimeTerrain::battlefield(),
                AnimeTerrainStyle::battlefield(),
            )
        },
    ),
];

pub(super) const STYLES: [Preset<AnimeTerrainStyle>; 8] = [
    ("Prairie", AnimeTerrainStyle::meadow),
    ("Ensoleillé", AnimeTerrainStyle::sunny),
    ("Automne", AnimeTerrainStyle::autumn),
    ("Montagne", AnimeTerrainStyle::alpine),
    ("Côte", AnimeTerrainStyle::coast),
    ("Hiver", AnimeTerrainStyle::winter),
    ("Coquelicots", AnimeTerrainStyle::poppies),
    ("Champ de bataille", AnimeTerrainStyle::battlefield),
];

pub(super) const PROFILES: [Preset<RoadProfile>; 4] = [
    ("Campagne", RoadProfile::country),
    ("Rue", RoadProfile::street),
    ("Avenue", RoadProfile::avenue),
    ("Voie étroite", RoadProfile::lane),
];

pub(super) const PLANTS: [Preset<ScatterLayer>; 10] = [
    ("Herbe", ScatterLayer::grass),
    ("Fleurs", ScatterLayer::flowers),
    ("Coquelicots", ScatterLayer::poppies),
    ("Arbres", ScatterLayer::trees),
    ("Sapins", ScatterLayer::pines),
    ("Sapins enneigés", ScatterLayer::snowy_pines),
    ("Rochers", ScatterLayer::rocks),
    ("Arbres morts", ScatterLayer::dead_trees),
    ("Barbelés", ScatterLayer::barbed_wire),
    ("Objets", ScatterLayer::objects),
];
