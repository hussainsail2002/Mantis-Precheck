//! Speeds and feeds.
//!
//! The KUKA cell runs one constant print speed for the whole part. The
//! speed is set by the SMALLEST layer: that layer takes exactly the target
//! layer time, and every bigger layer takes longer. This guarantees no layer
//! is printed faster than the target.
//!
//! Travel (non-print) moves run faster than printing, by
//! `travel_speed_factor` (default 1.5x), so a layer's time is
//!   print length / v  +  travel length / (1.5 v).

use crate::mesh::Mesh;
use crate::slicer::{slice_at, P2};
use crate::toolpath::{layer_path, LayerPath, ModelType, PathWarning};
use serde::{Deserialize, Serialize};

pub const DEFAULT_LAYER_TIME_S: f64 = 90.0; // 1.5 min

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MachineLimits {
    pub min_speed_mm_s: f64,
    pub max_speed_mm_s: f64,
}

impl Default for MachineLimits {
    fn default() -> Self {
        // Placeholders until the real KUKA cell values are entered.
        Self { min_speed_mm_s: 5.0, max_speed_mm_s: 250.0 }
    }
}

/// Everything the user enters on the left-hand panel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrintSettings {
    pub model_type: ModelType,
    pub bead_width_mm: f64,
    /// Bead height = layer height.
    pub bead_height_mm: f64,
    /// Target time for the smallest layer, seconds. Default 90 s.
    pub target_layer_time_s: f64,
    /// Travel speed = print speed x this factor. Default 1.5.
    pub travel_speed_factor: f64,
    pub limits: MachineLimits,
}

impl Default for PrintSettings {
    fn default() -> Self {
        Self {
            model_type: ModelType::Solid,
            bead_width_mm: 7.0,
            bead_height_mm: 3.0,
            target_layer_time_s: DEFAULT_LAYER_TIME_S,
            travel_speed_factor: 1.5,
            limits: MachineLimits::default(),
        }
    }
}

impl PrintSettings {
    /// Volumetric flow (mm³/s) needed at a given print speed.
    pub fn flow_at(&self, speed_mm_s: f64) -> f64 {
        speed_mm_s * self.bead_width_mm * self.bead_height_mm
    }

    /// "Print-equivalent" length of a layer: travel counts less because it
    /// runs faster. Layer time = this / print speed.
    pub fn effective_length_mm(&self, p: &LayerPath) -> f64 {
        p.print_length_mm + p.travel_length_mm / self.travel_speed_factor.max(1e-6)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LayerPlan {
    pub index: usize,
    pub z_mm: f64,
    pub path: LayerPath,
    /// Time this layer takes at the common print speed, seconds.
    pub layer_time_s: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub enum PlanWarning {
    /// The smallest-layer speed is above the machine maximum. The speed is
    /// capped, so the smallest layer will take longer than the target.
    SpeedCappedAtMax { wanted_mm_s: f64 },
    /// The smallest-layer speed is below the machine minimum. The speed is
    /// raised, so the smallest layer will be faster than the target.
    SpeedRaisedToMin { wanted_mm_s: f64 },
    /// Layers that need travel moves (holes or separate islands).
    LayersWithTravel { layers: Vec<usize> },
    /// Layers where a feature is thinner than the bead.
    LayersWithThinFeatures { layers: Vec<usize> },
    /// Solid model has gaps (not watertight) on these layers.
    LayersWithOpenLoops { layers: Vec<usize> },
    NothingToPrint,
    /// The user set the print speed; `auto_mm_s` is what the app would use.
    ManualSpeed { auto_mm_s: f64 },
    /// The manual speed is outside the machine limits.
    ManualSpeedOutsideLimits { min_mm_s: f64, max_mm_s: f64 },
    /// At the manual speed the smallest layer is quicker than the target
    /// layer time (less time to cool before the next layer).
    LayerFasterThanTarget { layer: usize, layer_time_s: f64 },
}

#[derive(Debug, Clone, Serialize)]
pub struct PrintPlan {
    pub settings: PrintSettings,
    pub layers: Vec<LayerPlan>,
    /// Index of the smallest layer, which sets the speed.
    pub reference_layer: Option<usize>,
    /// Common print speed for every layer, mm/s.
    pub print_speed_mm_s: f64,
    /// Travel (non-print) speed, mm/s.
    pub travel_speed_mm_s: f64,
    /// Volumetric flow at that speed, mm³/s.
    pub flow_mm3_s: f64,
    pub min_layer_time_s: f64,
    pub max_layer_time_s: f64,
    pub total_time_s: f64,
    pub total_print_path_m: f64,
    pub total_travel_path_m: f64,
    pub warnings: Vec<PlanWarning>,
}

impl PrintPlan {
    /// Volume of material laid down: print path × bead width × bead height,
    /// mm³. Travel moves do not extrude.
    pub fn printed_volume_mm3(&self) -> f64 {
        self.total_print_path_m * 1000.0 * self.settings.bead_width_mm * self.settings.bead_height_mm
    }

    /// The same plan at a print speed the user chose. Layer times, total
    /// time, travel speed and flow follow the new speed; the paths do not
    /// change, so no re-slicing is needed. Machine limits are not applied to
    /// a manual speed; going outside them gives a warning instead.
    pub fn with_manual_speed(&self, speed_mm_s: f64) -> PrintPlan {
        let s = &self.settings;
        let v = speed_mm_s.max(0.01);
        let mut p = self.clone();
        let auto = if self.warnings.iter().any(|w| matches!(w, PlanWarning::ManualSpeed { .. })) {
            // Already manual: keep the original automatic speed.
            self.warnings.iter().find_map(|w| if let PlanWarning::ManualSpeed { auto_mm_s } = w { Some(*auto_mm_s) } else { None }).unwrap()
        } else {
            self.print_speed_mm_s
        };
        p.warnings.retain(|w| {
            !matches!(
                w,
                PlanWarning::SpeedCappedAtMax { .. }
                    | PlanWarning::SpeedRaisedToMin { .. }
                    | PlanWarning::ManualSpeed { .. }
                    | PlanWarning::ManualSpeedOutsideLimits { .. }
                    | PlanWarning::LayerFasterThanTarget { .. }
            )
        });
        p.warnings.insert(0, PlanWarning::ManualSpeed { auto_mm_s: auto });
        if v > s.limits.max_speed_mm_s || v < s.limits.min_speed_mm_s {
            p.warnings.insert(1, PlanWarning::ManualSpeedOutsideLimits { min_mm_s: s.limits.min_speed_mm_s, max_mm_s: s.limits.max_speed_mm_s });
        }
        for l in &mut p.layers {
            l.layer_time_s = s.effective_length_mm(&l.path) / v;
        }
        let printing = || p.layers.iter().filter(|l| !l.path.is_empty());
        p.min_layer_time_s = printing().map(|l| l.layer_time_s).fold(f64::MAX, f64::min);
        p.max_layer_time_s = printing().map(|l| l.layer_time_s).fold(0.0, f64::max);
        p.total_time_s = p.layers.iter().map(|l| l.layer_time_s).sum();
        p.print_speed_mm_s = v;
        p.travel_speed_mm_s = v * s.travel_speed_factor;
        p.flow_mm3_s = s.flow_at(v);
        if let Some(r) = p.reference_layer {
            let t = p.layers[r].layer_time_s;
            if t < s.target_layer_time_s - 1e-6 {
                p.warnings.push(PlanWarning::LayerFasterThanTarget { layer: r, layer_time_s: t });
            }
        }
        p
    }

    pub fn is_manual(&self) -> bool {
        self.warnings.iter().any(|w| matches!(w, PlanWarning::ManualSpeed { .. }))
    }
}

/// Heights at which each layer is sliced: the middle of each bead.
pub fn layer_heights(mesh: &Mesh, layer_height: f64) -> Vec<f64> {
    let b = mesh.bounds();
    let h = b.max.z - b.min.z;
    let n = (h / layer_height).ceil().max(1.0) as usize;
    (0..n)
        .map(|i| b.min.z + (i as f64 + 0.5) * layer_height)
        .filter(|z| *z < b.max.z)
        .collect()
}

/// Slice every layer, build toolpaths, and pick the common print speed.
pub fn plan_print(mesh: &Mesh, s: &PrintSettings) -> PrintPlan {
    // 1. Toolpaths, layer by layer, carrying the end point forward so the
    //    seam lines up.
    let mut paths: Vec<LayerPath> = Vec::new();
    let mut pos: Option<P2> = None;
    for (i, z) in layer_heights(mesh, s.bead_height_mm).into_iter().enumerate() {
        let lp = layer_path(&slice_at(mesh, z), s.model_type, s.bead_width_mm, i, pos);
        if let Some(e) = lp.end_point() {
            pos = Some(e);
        }
        paths.push(lp);
    }

    // 2. Smallest layer (shortest time-equivalent length) sets the speed.
    let reference = paths
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.is_empty())
        .min_by(|a, b| s.effective_length_mm(a.1).partial_cmp(&s.effective_length_mm(b.1)).unwrap())
        .map(|(i, _)| i);

    let mut warnings = Vec::new();
    let Some(r) = reference else {
        warnings.push(PlanWarning::NothingToPrint);
        return PrintPlan {
            settings: s.clone(),
            layers: Vec::new(),
            reference_layer: None,
            print_speed_mm_s: 0.0,
            travel_speed_mm_s: 0.0,
            flow_mm3_s: 0.0,
            min_layer_time_s: 0.0,
            max_layer_time_s: 0.0,
            total_time_s: 0.0,
            total_print_path_m: 0.0,
            total_travel_path_m: 0.0,
            warnings,
        };
    };
    let wanted = s.effective_length_mm(&paths[r]) / s.target_layer_time_s;
    let speed = wanted.clamp(s.limits.min_speed_mm_s, s.limits.max_speed_mm_s);
    if wanted > s.limits.max_speed_mm_s {
        warnings.push(PlanWarning::SpeedCappedAtMax { wanted_mm_s: wanted });
    } else if wanted < s.limits.min_speed_mm_s {
        warnings.push(PlanWarning::SpeedRaisedToMin { wanted_mm_s: wanted });
    }

    // 3. Per-layer times and summary warnings.
    let collect = |f: &dyn Fn(&PathWarning) -> bool| -> Vec<usize> {
        paths
            .iter()
            .enumerate()
            .filter(|(_, p)| p.warnings.iter().any(f))
            .map(|(i, _)| i)
            .collect()
    };
    let travel = collect(&|w| matches!(w, PathWarning::TravelMoves { .. }));
    let thin = collect(&|w| matches!(w, PathWarning::FeatureThinnerThanBead { .. }));
    let open = collect(&|w| matches!(w, PathWarning::OpenLoopInSolid { .. }));
    if !travel.is_empty() {
        warnings.push(PlanWarning::LayersWithTravel { layers: travel });
    }
    if !thin.is_empty() {
        warnings.push(PlanWarning::LayersWithThinFeatures { layers: thin });
    }
    if !open.is_empty() {
        warnings.push(PlanWarning::LayersWithOpenLoops { layers: open });
    }

    let layers: Vec<LayerPlan> = paths
        .into_iter()
        .enumerate()
        .map(|(i, p)| LayerPlan { index: i, z_mm: p.z, layer_time_s: s.effective_length_mm(&p) / speed, path: p })
        .collect();
    let printing = layers.iter().filter(|l| !l.path.is_empty());
    let min_t = printing.clone().map(|l| l.layer_time_s).fold(f64::MAX, f64::min);
    let max_t = printing.map(|l| l.layer_time_s).fold(0.0, f64::max);

    PrintPlan {
        settings: s.clone(),
        reference_layer: Some(r),
        print_speed_mm_s: speed,
        travel_speed_mm_s: speed * s.travel_speed_factor,
        flow_mm3_s: s.flow_at(speed),
        min_layer_time_s: min_t,
        max_layer_time_s: max_t,
        total_time_s: layers.iter().map(|l| l.layer_time_s).sum(),
        total_print_path_m: layers.iter().map(|l| l.path.print_length_mm).sum::<f64>() / 1000.0,
        total_travel_path_m: layers.iter().map(|l| l.path.travel_length_mm).sum::<f64>() / 1000.0,
        layers,
        warnings,
    }
}
