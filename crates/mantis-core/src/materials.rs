//! Material library: one extruder sheet per material.
//!
//! Each material is a CSV file in the materials folder (it opens in Excel):
//!
//! ```text
//! Mantis material,ASA-CF
//! Based on,PPGF
//! Print result weight,3
//! Drop inherited rows after own results at N flows,3
//! Density (g/cm3),1.12
//! Bulk density in silo (g/cm3),0.56
//! Warp factor,1
//!
//! print speed (mm/s),bead width (mm),bead height (mm),volumetric output (mm3/s),extruder speed,source,note,date
//! 20,7,3,420,10.73,inherited,,
//! 30,7,3,630,15.10,print,slight bulge,2026-11-28
//! ```
//!
//! * `sheet`: measured calibration rows for this material.
//! * `inherited`: rows copied from the base material when this material was
//!   created. They are used until the material has its own print results
//!   at enough different flows, then they stop counting.
//! * `print`: values the operator confirmed on real prints.
//!
//! PPGF is built in and is written to the folder the first time.
//!
//! Density is the solid density of the printed material and gives the part
//! mass. Bulk density is how heavy the loose pellets are in the silo; if it
//! is blank, half the solid density is used (a common rule of thumb for
//! pellets).

use crate::extruder::{CalPoint, ExtruderProfile, PointSource};
use std::path::{Path, PathBuf};

pub const BUILTIN: &str = "PPGF";
/// PPGF (PP + 30 % glass fibre) solid density, g/cm³ (typical datasheet value).
pub const BUILTIN_DENSITY: f64 = 1.12;
/// Bulk density used when none is entered: this share of the solid density.
pub const DEFAULT_BULK_FACTOR: f64 = 0.5;
const BUILTIN_CSV: &str = include_str!("../data/PPGF.csv");
/// The PPGF sheet as v1 wrote it (no density lines), for tests.
#[cfg(test)]
pub(crate) const BUILTIN_CSV_V1: &str = include_str!("../tests/fixtures/PPGF_v1.csv");
const HEADER: [&str; 8] = [
    "print speed (mm/s)",
    "bead width (mm)",
    "bead height (mm)",
    "volumetric output (mm3/s)",
    "extruder speed",
    "source",
    "note",
    "date",
];

#[derive(Debug, Clone)]
pub struct Material {
    pub name: String,
    pub based_on: Option<String>,
    pub profile: ExtruderProfile,
    /// Solid density of the printed material, g/cm³.
    pub density_g_cm3: Option<f64>,
    /// Loose pellet density in the silo, g/cm³. None = density × 0.5.
    pub bulk_density_g_cm3: Option<f64>,
    /// Scales the warp risk. 1 = as computed; adjusted by print feedback.
    pub warp_factor: f64,
}

/// How the base did on a real print, for adjusting the warp factor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseResult {
    /// Held down fine.
    NoLift,
    /// Lifted a little at some points.
    SomeLift,
    /// Lifted badly.
    BadLift,
}

impl Material {
    /// Nudge the warp factor after a print. Kept between 0.5 and 2.
    pub fn record_base_result(&mut self, r: BaseResult) {
        let k = match r {
            BaseResult::NoLift => 0.95,
            BaseResult::SomeLift => 1.10,
            BaseResult::BadLift => 1.25,
        };
        self.warp_factor = (self.warp_factor * k).clamp(0.5, 2.0);
    }

    pub fn density(&self) -> Option<f64> {
        self.density_g_cm3.filter(|d| *d > 0.0)
    }
    /// Bulk density to use for the silo: the entered value, or half the
    /// solid density.
    pub fn bulk_density(&self) -> Option<f64> {
        self.bulk_density_g_cm3.filter(|d| *d > 0.0).or_else(|| self.density().map(|d| d * DEFAULT_BULK_FACTOR))
    }
    pub fn bulk_is_estimated(&self) -> bool {
        self.bulk_density_g_cm3.filter(|d| *d > 0.0).is_none()
    }
}

/// Check a density entered by the user (g/cm³).
pub fn validate_density(d: f64) -> Result<(), String> {
    if d.is_finite() && (0.05..=25.0).contains(&d) {
        Ok(())
    } else {
        Err("density must be between 0.05 and 25 g/cm³".into())
    }
}

pub struct MaterialLibrary {
    pub dir: PathBuf,
}

impl MaterialLibrary {
    /// Open (and create if needed) the library folder. Writes the built-in
    /// PPGF sheet if it is not there.
    pub fn open(dir: impl Into<PathBuf>) -> Result<Self, String> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let lib = Self { dir };
        if !lib.path_of(BUILTIN).exists() {
            write_atomic(&lib.path_of(BUILTIN), BUILTIN_CSV)?;
        }
        Ok(lib)
    }

    pub fn path_of(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}.csv"))
    }

    /// Material names, PPGF first, the rest A to Z.
    pub fn list(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.dir)
            .map(|rd| {
                rd.filter_map(|e| e.ok())
                    .map(|e| e.path())
                    .filter(|p| p.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("csv")))
                    .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
                    .collect()
            })
            .unwrap_or_default();
        names.sort_by_key(|n| (n != BUILTIN, n.to_lowercase()));
        names
    }

    pub fn exists(&self, name: &str) -> bool {
        self.list().iter().any(|n| n.eq_ignore_ascii_case(name))
    }

    pub fn load(&self, name: &str) -> Result<Material, String> {
        let text = std::fs::read_to_string(self.path_of(name)).map_err(|e| format!("cannot read material {name}: {e}"))?;
        let mut m = parse(name, &text)?;
        // A PPGF sheet written by v1 has no density: use the built-in value.
        if name.eq_ignore_ascii_case(BUILTIN) && m.density().is_none() {
            m.density_g_cm3 = Some(BUILTIN_DENSITY);
        }
        Ok(m)
    }

    pub fn save(&self, m: &Material) -> Result<(), String> {
        write_atomic(&self.path_of(&m.name), &to_csv(m)?)
    }

    /// Create a new material whose data starts as a copy of `base`
    /// (all of base's rows, marked as inherited). `density` is the solid
    /// density and `bulk_density` the loose pellet density in g/cm³
    /// (None = half the solid density).
    pub fn create(&self, name: &str, base: &str, density: f64, bulk_density: Option<f64>) -> Result<Material, String> {
        let name = name.trim();
        validate_name(name)?;
        validate_density(density)?;
        if let Some(b) = bulk_density {
            validate_density(b).map_err(|_| "bulk density must be between 0.05 and 25 g/cm³".to_string())?;
            if b > density {
                return Err("bulk density cannot be more than the solid density".into());
            }
        }
        if self.exists(name) {
            return Err(format!("a material called '{name}' already exists"));
        }
        let b = self.load(base)?;
        let mut profile = ExtruderProfile::new(name, b.profile.extruder_unit.clone());
        profile.field_weight = b.profile.field_weight;
        profile.drop_inherited_after = b.profile.drop_inherited_after;
        profile.points = b
            .profile
            .points
            .iter()
            .map(|p| CalPoint { source: PointSource::Inherited, ..p.clone() })
            .collect();
        let m = Material {
            name: name.to_string(),
            based_on: Some(b.name),
            profile,
            density_g_cm3: Some(density),
            bulk_density_g_cm3: bulk_density,
            warp_factor: b.warp_factor,
        };
        self.save(&m)?;
        Ok(m)
    }

    /// Move a material's sheet to the "deleted" subfolder (recoverable).
    /// The built-in material cannot be deleted.
    pub fn delete(&self, name: &str) -> Result<(), String> {
        if name.eq_ignore_ascii_case(BUILTIN) {
            return Err(format!("{BUILTIN} is built in and cannot be deleted"));
        }
        let bin = self.dir.join("deleted");
        std::fs::create_dir_all(&bin).map_err(|e| e.to_string())?;
        let mut target = bin.join(format!("{name}.csv"));
        let mut n = 2;
        while target.exists() {
            target = bin.join(format!("{name} ({n}).csv"));
            n += 1;
        }
        std::fs::rename(self.path_of(name), target).map_err(|e| e.to_string())
    }
}

pub fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name.len() > 40 {
        return Err("name must be 1 to 40 characters".into());
    }
    if name.starts_with('.') || name.ends_with('.') || name.ends_with(' ') {
        return Err("name cannot start or end with a dot or end with a space".into());
    }
    if let Some(c) = name.chars().find(|c| !(c.is_alphanumeric() || " -_.+()%".contains(*c))) {
        return Err(format!("'{c}' is not allowed in a material name"));
    }
    let upper = name.to_ascii_uppercase();
    let stem = upper.split('.').next().unwrap_or("");
    let reserved = ["CON", "PRN", "AUX", "NUL"];
    if reserved.contains(&stem) || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.len() == 4) {
        return Err(format!("'{name}' is reserved by Windows"));
    }
    Ok(())
}

fn source_str(s: PointSource) -> &'static str {
    match s {
        PointSource::Sheet => "sheet",
        PointSource::Inherited => "inherited",
        PointSource::Field => "print",
    }
}

fn to_csv(m: &Material) -> Result<String, String> {
    let mut w = csv::WriterBuilder::new().flexible(true).from_writer(Vec::new());
    let p = &m.profile;
    let e = |e: csv::Error| e.to_string();
    w.write_record(["Mantis material", &m.name]).map_err(e)?;
    w.write_record(["Based on", m.based_on.as_deref().unwrap_or("")]).map_err(e)?;
    w.write_record(["Print result weight", &p.field_weight.to_string()]).map_err(e)?;
    w.write_record(["Drop inherited rows after own results at N flows", &p.drop_inherited_after.to_string()]).map_err(e)?;
    let num = |v: Option<f64>| v.map(|x| x.to_string()).unwrap_or_default();
    w.write_record(["Density (g/cm3)", &num(m.density_g_cm3)]).map_err(e)?;
    w.write_record(["Bulk density in silo (g/cm3)", &num(m.bulk_density_g_cm3)]).map_err(e)?;
    w.write_record(["Warp factor", &format!("{:.3}", m.warp_factor)]).map_err(e)?;
    w.write_record([""]).map_err(e)?;
    w.write_record(HEADER).map_err(e)?;
    for q in &p.points {
        w.write_record([
            q.print_speed_mm_s.to_string(),
            q.bead_width_mm.to_string(),
            q.bead_height_mm.to_string(),
            format!("{:.4}", q.flow_mm3_s).trim_end_matches('0').trim_end_matches('.').to_string(),
            q.extruder_speed.to_string(),
            source_str(q.source).to_string(),
            q.note.clone(),
            q.date.clone(),
        ])
        .map_err(e)?;
    }
    String::from_utf8(w.into_inner().map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

/// Parse a material sheet. The name comes from the file name.
pub fn parse(name: &str, text: &str) -> Result<Material, String> {
    let mut rdr = csv::ReaderBuilder::new().has_headers(false).flexible(true).from_reader(text.as_bytes());
    let mut profile = ExtruderProfile::new(name, "");
    let mut based_on = None;
    let (mut density, mut bulk, mut warp) = (None, None, 1.0);
    let mut in_data = false;
    for (i, rec) in rdr.records().enumerate() {
        let rec = rec.map_err(|e| format!("{name}.csv line {}: {e}", i + 1))?;
        let cell = |k: usize| rec.get(k).unwrap_or("").trim();
        if !in_data {
            let key = cell(0).to_lowercase();
            if key.contains("extruder") || (key.contains("speed") && cell(1).to_lowercase().contains("width")) {
                in_data = true;
            } else if key.starts_with("based on") {
                based_on = Some(cell(1).to_string()).filter(|s| !s.is_empty());
            } else if key.starts_with("print result weight") {
                profile.field_weight = cell(1).parse().unwrap_or(3.0);
            } else if key.starts_with("drop inherited") {
                profile.drop_inherited_after = cell(1).parse().unwrap_or(3);
            } else if key.starts_with("warp factor") {
                warp = cell(1).parse::<f64>().ok().filter(|v| *v > 0.0).unwrap_or(1.0);
            } else if key.starts_with("bulk density") {
                bulk = cell(1).parse::<f64>().ok().filter(|v| *v > 0.0);
            } else if key.starts_with("density") {
                density = cell(1).parse::<f64>().ok().filter(|v| *v > 0.0);
            }
            continue;
        }
        let num = |k: usize| cell(k).parse::<f64>().ok();
        let (Some(v), Some(w), Some(h), Some(e)) = (num(0), num(1), num(2), num(4)) else {
            continue; // blank or comment row
        };
        let source = match cell(5).to_lowercase().as_str() {
            "print" | "field" => PointSource::Field,
            "inherited" | "base" => PointSource::Inherited,
            _ => PointSource::Sheet,
        };
        profile.points.push(CalPoint {
            print_speed_mm_s: v,
            bead_width_mm: w,
            bead_height_mm: h,
            flow_mm3_s: v * w * h,
            extruder_speed: e,
            source,
            note: cell(6).to_string(),
            date: cell(7).to_string(),
        });
    }
    if !in_data {
        return Err(format!("{name}.csv has no data header row"));
    }
    Ok(Material { name: name.to_string(), based_on, profile, density_g_cm3: density, bulk_density_g_cm3: bulk, warp_factor: warp })
}

/// Write via a temporary file and rename, so a crash never leaves a
/// half-written sheet.
fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("csv.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("cannot save {}: {e}", path.display()))
}
