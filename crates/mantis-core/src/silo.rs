//! Material needed in the silo.
//!
//! Printed volume = print path length × bead width × bead height (travel
//! moves do not extrude). Printed mass = volume × material density.
//!
//! The silo is an inverted cone (outlet at the bottom) with a cylinder on
//! top. Pellets sit in it loose, so the silo volume uses the material's
//! bulk density, not its solid density. Material below `reserve_height_mm`
//! (measured up from the outlet) is never counted as usable: the feeder
//! needs that much head to keep feeding steadily.
//!
//! Material to load = reserve + printed mass × (1 + margin) + purge.
//!
//! The silo dimensions are machine settings, not user settings. They live
//! in `silo.json` in the app's config folder and are not shown in the UI.

use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Silo {
    /// Inside diameter of the cylinder (= top of the cone), mm.
    pub cylinder_diameter_mm: f64,
    /// Height of the straight cylinder section, mm.
    pub cylinder_height_mm: f64,
    /// Height of the cone, outlet to where the cylinder starts, mm.
    pub cone_height_mm: f64,
    /// Diameter of the outlet at the bottom of the cone, mm (0 = sharp point).
    pub outlet_diameter_mm: f64,
    /// Material below this height (from the outlet) is a reserve that is
    /// never used up, mm.
    pub reserve_height_mm: f64,
    /// Extra on top of the printed mass, percent.
    pub safety_margin_pct: f64,
    /// Fixed allowance for purging / start-up, kg.
    pub purge_kg: f64,
}

impl Default for Silo {
    fn default() -> Self {
        // Vitruvian silo, measured outside on 2026-12-01 (inches, to mm):
        // total height 53 in, cylinder 39 in (so cone 14 in), circumference
        // 76 in where the cone meets the cylinder and 30 in at the outlet.
        const IN: f64 = 25.4;
        Self {
            cylinder_diameter_mm: 76.0 * IN / std::f64::consts::PI, // 614.5 mm
            cylinder_height_mm: 39.0 * IN,                          // 990.6 mm
            cone_height_mm: 14.0 * IN,                              // 355.6 mm
            outlet_diameter_mm: 30.0 * IN / std::f64::consts::PI,   // 242.6 mm
            // Feeds all the way down to the outlet: no dead reserve.
            reserve_height_mm: 0.0,
            // Measured outside; tell the user 10 % more than the part needs.
            safety_margin_pct: 10.0,
            purge_kg: 0.0,
        }
    }
}

impl Silo {
    pub fn total_height_mm(&self) -> f64 {
        self.cone_height_mm + self.cylinder_height_mm
    }

    fn radii(&self) -> (f64, f64) {
        (self.outlet_diameter_mm.max(0.0) / 2.0, self.cylinder_diameter_mm.max(0.0) / 2.0)
    }

    pub fn cone_volume_mm3(&self) -> f64 {
        self.volume_below_mm3(self.cone_height_mm)
    }

    pub fn capacity_mm3(&self) -> f64 {
        self.volume_below_mm3(self.total_height_mm())
    }

    /// Volume of material when filled to height `h` above the outlet, mm³.
    pub fn volume_below_mm3(&self, h: f64) -> f64 {
        let (ro, rc) = self.radii();
        let hc = self.cone_height_mm.max(0.0);
        let h = h.clamp(0.0, self.total_height_mm());
        if h <= hc {
            if hc <= 0.0 {
                return 0.0;
            }
            let r = ro + (rc - ro) * h / hc;
            PI * h / 3.0 * (ro * ro + ro * r + r * r)
        } else {
            let cone = PI * hc / 3.0 * (ro * ro + ro * rc + rc * rc);
            cone + PI * rc * rc * (h - hc)
        }
    }

    /// Fill height (from the outlet) that holds volume `v`, mm. Capped at the
    /// top of the silo.
    pub fn height_for_volume_mm(&self, v: f64) -> f64 {
        let top = self.total_height_mm();
        if v <= 0.0 {
            return 0.0;
        }
        if v >= self.capacity_mm3() {
            return top;
        }
        // volume_below is monotonic: bisection is simple and exact enough.
        let (mut lo, mut hi) = (0.0, top);
        for _ in 0..80 {
            let mid = 0.5 * (lo + hi);
            if self.volume_below_mm3(mid) < v {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        0.5 * (lo + hi)
    }

    pub fn check(&self) -> Result<(), String> {
        let ok = |v: f64| v.is_finite() && v >= 0.0;
        if !(self.cylinder_diameter_mm > 0.0 && self.cylinder_height_mm >= 0.0 && self.cone_height_mm >= 0.0) {
            return Err("silo: cylinder diameter must be > 0 and heights >= 0".into());
        }
        if self.total_height_mm() <= 0.0 {
            return Err("silo: total height must be > 0".into());
        }
        if !ok(self.outlet_diameter_mm) || self.outlet_diameter_mm > self.cylinder_diameter_mm {
            return Err("silo: outlet diameter must be between 0 and the cylinder diameter".into());
        }
        if !ok(self.reserve_height_mm) || self.reserve_height_mm >= self.total_height_mm() {
            return Err("silo: reserve height must be below the top of the silo".into());
        }
        if !ok(self.safety_margin_pct) || !ok(self.purge_kg) {
            return Err("silo: margin and purge must be >= 0".into());
        }
        Ok(())
    }

    /// Read `silo.json`. If it does not exist, write the defaults there so
    /// they can be edited. A broken file falls back to the defaults and
    /// returns the error so it can be reported.
    pub fn load_or_create(path: &Path) -> (Self, Option<String>) {
        match std::fs::read_to_string(path) {
            Ok(text) => match serde_json::from_str::<Silo>(&text) {
                Ok(s) => match s.check() {
                    Ok(()) => (s, None),
                    Err(e) => (Silo::default(), Some(format!("{}: {e}; using default silo", path.display()))),
                },
                Err(e) => (Silo::default(), Some(format!("{}: {e}; using default silo", path.display()))),
            },
            Err(_) => {
                let s = Silo::default();
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(path, serde_json::to_string_pretty(&s).unwrap_or_default());
                (s, None)
            }
        }
    }
}

/// What the operator needs to know before starting.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MaterialNeed {
    /// Volume of material laid down, cm³.
    pub printed_volume_cm3: f64,
    /// Mass of the printed part, kg.
    pub printed_mass_kg: f64,
    /// Printed mass + margin + purge: what will leave the silo, kg.
    pub used_mass_kg: f64,
    /// Material that stays in the bottom of the cone, kg.
    pub reserve_mass_kg: f64,
    /// Minimum to have in the silo before starting, kg.
    pub load_mass_kg: f64,
    /// Most the silo holds, kg.
    pub capacity_kg: f64,
    /// Fill height for `load_mass_kg`, mm from the outlet (capped at the top).
    pub fill_height_mm: f64,
    /// Fill level as a share of the silo's volume, 0..1 (capped at 1).
    pub fill_fraction: f64,
    /// True if one full load is enough.
    pub fits: bool,
    /// If it does not fit: how much to top up during the print, kg.
    pub top_up_kg: f64,
}

/// `density` and `bulk_density` in g/cm³.
pub fn material_need(printed_volume_mm3: f64, density: f64, bulk_density: f64, silo: &Silo) -> MaterialNeed {
    let vol_cm3 = printed_volume_mm3.max(0.0) / 1000.0;
    let printed = vol_cm3 * density / 1000.0;
    let used = printed * (1.0 + silo.safety_margin_pct / 100.0) + silo.purge_kg;
    // mm³ × g/cm³ / 1e6 = kg
    let kg_of = |v_mm3: f64| v_mm3 * bulk_density / 1.0e6;
    let mm3_of = |kg: f64| kg * 1.0e6 / bulk_density.max(1e-9);
    let reserve = kg_of(silo.volume_below_mm3(silo.reserve_height_mm));
    let load = reserve + used;
    let capacity = kg_of(silo.capacity_mm3());
    let fits = load <= capacity + 1e-9;
    let fill_h = silo.height_for_volume_mm(mm3_of(load));
    MaterialNeed {
        printed_volume_cm3: vol_cm3,
        printed_mass_kg: printed,
        used_mass_kg: used,
        reserve_mass_kg: reserve,
        load_mass_kg: load,
        capacity_kg: capacity,
        fill_height_mm: fill_h,
        fill_fraction: (silo.volume_below_mm3(fill_h) / silo.capacity_mm3()).clamp(0.0, 1.0),
        fits,
        top_up_kg: (load - capacity).max(0.0),
    }
}
