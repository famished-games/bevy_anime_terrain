//! Light, weather and ambience of the style.

use super::*;

/// Height of the sun, in degrees.
const MOMENTS: [(&str, f32); 6] = [
    ("Midi", 62.0),
    ("Après-midi", 42.0),
    ("Heure dorée", 17.0),
    ("Couchant", 7.0),
    ("Crépuscule", -2.0),
    ("Nuit", -20.0),
];

/// Name, then rain, falling snow, snow lying and storm.
const WEATHERS: [(&str, [f32; 4]); 4] = [
    ("Beau temps", [0.0, 0.0, 0.0, 0.0]),
    ("Pluie", [0.7, 0.0, 0.0, 0.0]),
    ("Orage", [1.0, 0.0, 0.0, 0.8]),
    ("Neige", [0.0, 0.6, 0.8, 0.0]),
];

fn light(ui: &mut Ui, style: &mut AnimeTerrainStyle) {
    egui::CollapsingHeader::new("Lumière")
        .default_open(true)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, height) in MOMENTS {
                    if ui.selectable_label(style.sun.y == height, name).clicked() {
                        style.sun.y = height;
                    }
                }
            });
            slider(ui, "Direction", &mut style.sun.x, -180.0..=180.0);
            slider(ui, "Hauteur du soleil", &mut style.sun.y, -30.0..=90.0)
                .on_hover_text("Sous 0, la nuit tombe et la lune se lève");
            slider(ui, "Chaleur", &mut style.warmth, 0.0..=1.0)
                .on_hover_text("À quel point la lumière devient dorée quand le soleil descend");
            slider(
                ui,
                "Ciel dans les ombres",
                &mut style.shade_light,
                0.0..=1.0,
            )
            .on_hover_text("À 0, les ombres sont des aplats sombres");
            slider(
                ui,
                "Soleil à travers l'herbe",
                &mut style.backlight,
                0.0..=1.0,
            )
            .on_hover_text("Se voit en regardant vers le soleil");
            slider(ui, "Halo", &mut style.glow, 0.0..=1.0);
            slider(ui, "Rayons de soleil", &mut style.rays, 0.0..=1.0)
                .on_hover_text("Quand le soleil est dans l'image");
        });
}

fn weather(ui: &mut Ui, style: &mut AnimeTerrainStyle) {
    egui::CollapsingHeader::new("Météo")
        .default_open(true)
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (name, [rain, snowfall, snow_cover, storm]) in WEATHERS {
                    let now = [style.rain, style.snowfall, style.snow_cover, style.storm];
                    if ui
                        .selectable_label(now == [rain, snowfall, snow_cover, storm], name)
                        .clicked()
                    {
                        style.rain = rain;
                        style.snowfall = snowfall;
                        style.snow_cover = snow_cover;
                        style.storm = storm;
                    }
                }
            });
            slider(ui, "Pluie", &mut style.rain, 0.0..=1.0)
                .on_hover_text("Le ciel se couvre et le sol se mouille");
            slider(ui, "Neige qui tombe", &mut style.snowfall, 0.0..=1.0);
            slider(ui, "Neige au sol", &mut style.snow_cover, 0.0..=1.0)
                .on_hover_text("Sur ce qui est tourné vers le ciel");
            slider(ui, "Orage", &mut style.storm, 0.0..=1.0)
                .on_hover_text("Éclairs, et des rafales");
            slider(ui, "Rafales", &mut style.gusts, 0.0..=1.0)
                .on_hover_text("Des coups de vent qui couchent l'herbe en passant");
        });
}

pub(super) fn ambience(ui: &mut Ui, style: &mut AnimeTerrainStyle) {
    ui.horizontal_wrapped(|ui| {
        for (name, make) in STYLES {
            if ui.button(name).clicked() {
                // The time of the day is chosen apart.
                *style = AnimeTerrainStyle {
                    sun: style.sun,
                    ..make()
                };
            }
        }
    });
    light(ui, style);
    weather(ui, style);
    let mut end = style.haze_range.y;
    if wide(ui, "Distance de vue", &mut end, 50.0..=4000.0)
        .on_hover_text("Le premier réglage à baisser si le jeu rame")
        .changed()
    {
        let start = style.haze_range.x / style.haze_range.y.max(1.0);
        style.haze_range = Vec2::new(end * start, end);
    }
    color(ui, "Ciel", &mut style.sky);
    color(ui, "Horizon et brume", &mut style.haze);
    slider(ui, "Nuages", &mut style.clouds, 0.0..=1.0)
        .on_hover_text("Leurs ombres passent sur le sol. À 0, ni nuages ni ombres");
    egui::ComboBox::from_label("Lointain")
        .selected_text(horizon_name(style.horizon))
        .show_ui(ui, |ui| {
            for horizon in Horizon::ALL {
                ui.selectable_value(&mut style.horizon, horizon, horizon_name(horizon));
            }
        });
    if style.horizon != Horizon::None {
        slider(
            ui,
            "Hauteur du lointain",
            &mut style.horizon_height,
            0.3..=2.0,
        );
        ui.checkbox(&mut style.surroundings, "Prolonger le terrain")
            .on_hover_text("Des collines continuent la carte jusqu'à la brume. Pas sur la mer");
    }
    egui::CollapsingHeader::new("Couleurs").show(ui, |ui| {
        let ([grass, light_grass], [dirt, dark_dirt]) = (&mut style.grass, &mut style.dirt);
        let [rock, strata] = &mut style.rock;
        for (name, value) in [
            ("Herbe sombre", grass),
            ("Herbe claire", light_grass),
            ("Ombre de l'herbe", &mut style.grass_shadow),
            ("Lumière de l'herbe", &mut style.grass_highlight),
            ("Terre claire", dirt),
            ("Terre sombre", dark_dirt),
            ("Ombre de la terre", &mut style.dirt_shadow),
            ("Roche", rock),
            ("Strates", strata),
            ("Ombre de la roche", &mut style.rock_shadow),
            ("Neige", &mut style.snow),
            ("Ombre de la neige", &mut style.snow_shadow),
            ("Sable", &mut style.sand),
            ("Ombre du sable", &mut style.sand_shadow),
            ("Eau", &mut style.water),
            ("Eau peu profonde", &mut style.shallow_water),
            ("Écume", &mut style.foam),
            ("Bitume", &mut style.asphalt),
            ("Ombre du bitume", &mut style.asphalt_shadow),
            ("Peinture des routes", &mut style.road_lines),
            ("Trottoirs", &mut style.sidewalk),
        ] {
            color(ui, name, value);
        }
    });
    egui::CollapsingHeader::new("Ombres et vent").show(ui, |ui| {
        slider(
            ui,
            "Seuil de l'ombre",
            &mut style.shadow_threshold,
            0.0..=1.0,
        );
        slider(
            ui,
            "Seuil de la lumière",
            &mut style.highlight_threshold,
            0.0..=1.2,
        );
        slider(ui, "Adoucissement", &mut style.softness, 0.0..=0.4);
        slider(ui, "Coups de pinceau", &mut style.brush, 0.0..=0.6);
        slider(ui, "Humidité", &mut style.wetness, 0.0..=1.0);
        slider(ui, "Force du vent", &mut style.wind_strength, 0.0..=1.5);
        slider(ui, "Vitesse du vent", &mut style.wind_speed, 0.0..=20.0);
        slider(
            ui,
            "Longueur des vagues",
            &mut style.wind_wavelength,
            2.0..=60.0,
        );
    });
}
