//! Names shown for tools, surfaces, landforms, plants and road settings.

use super::*;

pub(super) fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => "Sélection",
        Tool::Sculpt => "Sculpter",
        Tool::Landform => "Reliefs",
        Tool::Surface => "Sol",
        Tool::Road => "Routes",
        Tool::Plants => "Plantes",
        Tool::Trees => "Arbres",
        Tool::Props => "Objets",
        Tool::Shafts => "Rayons",
    }
}

pub(super) fn surface_name(surface: Surface) -> &'static str {
    match surface {
        Surface::Grass => "Herbe",
        Surface::Dirt => "Terre",
        Surface::Rock => "Roche",
        Surface::Snow => "Neige",
        Surface::Sand => "Sable",
    }
}

pub(super) fn landform_name(kind: LandformKind) -> &'static str {
    match kind {
        LandformKind::Hill => "Colline",
        LandformKind::Mountain => "Montagne",
        LandformKind::Plateau => "Plateau à falaises",
        LandformKind::Basin => "Cuvette",
    }
}

pub(super) fn habitat_name(habitat: Habitat) -> &'static str {
    match habitat {
        Habitat::Grass => "Herbe",
        Habitat::BareGround => "Terre et sable",
        Habitat::Soil => "Herbe, terre et neige",
        Habitat::Rock => "Roche",
        Habitat::Snow => "Neige",
        Habitat::Sand => "Sable",
        Habitat::Anywhere => "Partout",
    }
}

pub(super) fn mesh_name(mesh: &PlantMesh) -> String {
    match mesh {
        PlantMesh::Grass | PlantMesh::GrassFar => "Herbe".into(),
        PlantMesh::Flower => "Fleurs".into(),
        PlantMesh::Poppy | PlantMesh::PoppyMiddle | PlantMesh::PoppyFar => "Coquelicots".into(),
        PlantMesh::DeadTree => "Arbres morts".into(),
        PlantMesh::BarbedWire | PlantMesh::BarbedWireFar => "Barbelés".into(),
        PlantMesh::Pine | PlantMesh::PineFar => "Sapins".into(),
        PlantMesh::SnowyPine | PlantMesh::SnowyPineFar => "Sapins enneigés".into(),
        PlantMesh::Tree | PlantMesh::TreeFar => "Arbres".into(),
        PlantMesh::Rock => "Rochers".into(),
        PlantMesh::File(path) if path.is_empty() => "(choisir un modèle)".into(),
        PlantMesh::File(path) => pretty(path),
        PlantMesh::Design(_) => "Arbre".into(),
        PlantMesh::Picture => "Image 2D".into(),
        PlantMesh::Custom(_) => "Maillage du jeu".into(),
    }
}

pub(super) fn layer_name(layer: &ScatterLayer) -> String {
    if layer.name.is_empty() {
        mesh_name(&layer.mesh)
    } else {
        layer.name.clone()
    }
}

pub(super) fn rails_name(rails: GuardRails) -> &'static str {
    match rails {
        GuardRails::None => "aucune",
        GuardRails::Drops => "côté vide",
        GuardRails::Both => "des deux côtés",
    }
}

pub(super) fn line_name(line: CenterLine) -> &'static str {
    match line {
        CenterLine::None => "aucune",
        CenterLine::Dashed => "pointillés",
        CenterLine::Solid => "continue",
        CenterLine::Double => "double",
    }
}

pub(super) fn horizon_name(horizon: Horizon) -> &'static str {
    match horizon {
        Horizon::None => "Aucun",
        Horizon::Hills => "Collines",
        Horizon::Forest => "Forêts",
        Horizon::Mountains => "Montagnes",
        Horizon::SnowyMountains => "Montagnes enneigées",
        Horizon::Islands => "Îles",
    }
}
