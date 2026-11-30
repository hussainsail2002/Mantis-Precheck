//! Saves settings between sessions in the user's app-data folder.
//! Material data lives in the materials folder (one sheet per material).
//! `profile` and `sheet_name` are only read, to move v0.3 data across.

use mantis_core::{ExtruderProfile, PrintSettings, WarpSettings};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Serialize, Deserialize, Default)]
pub struct Saved {
    pub settings: Option<PrintSettings>,
    pub profile: Option<ExtruderProfile>,
    pub sheet_name: Option<String>,
    pub last_model: Option<PathBuf>,
    /// Selected material name.
    #[serde(default)]
    pub material: Option<String>,
    /// Folder holding one sheet per material.
    #[serde(default)]
    pub materials_dir: Option<PathBuf>,
    /// Warp map and tab spacing settings.
    #[serde(default)]
    pub warp: Option<WarpSettings>,
}

pub fn path() -> Option<PathBuf> {
    directories::ProjectDirs::from("com", "Vitruvian", "MantisPreCheck").map(|d| d.config_dir().join("state.json"))
}

pub fn load() -> Saved {
    path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save(s: &Saved) -> Result<(), String> {
    let p = path().ok_or("no app-data folder")?;
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
    std::fs::write(p, text).map_err(|e| e.to_string())
}

/// Default materials folder: %APPDATA%\Vitruvian\MantisPreCheck\data\materials on Windows.
pub fn default_materials_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("com", "Vitruvian", "MantisPreCheck").map(|d| d.data_dir().join("materials"))
}

/// Silo shape file (machine setting, edited by hand, not shown in the app):
/// %APPDATA%\Vitruvian\MantisPreCheck\config\silo.json on Windows.
pub fn silo_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("com", "Vitruvian", "MantisPreCheck").map(|d| d.config_dir().join("silo.json"))
}
