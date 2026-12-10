use crate::persist::{self, Saved};
use crate::theme::{self, card, check_row, heading, muted, num, section};
use crate::viewer::{self, Camera, DisplayMesh, ViewOptions};
use crate::worker::{Job, Msg, Worker};
use eframe::egui::{self, Color32, RichText};
use mantis_core::extruder::PointSource;
use mantis_core::materials::{validate_density, BaseResult, Material, MaterialLibrary, BUILTIN};
use mantis_core::speeds::PlanWarning;
use mantis_core::toolpath::ModelType;
use mantis_core::{material_need, warp_map, ExtruderProfile, MaterialNeed, Mesh, PrintPlan, PrintSettings, Silo, WarpLevel, WarpMap, WarpSettings};
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

const DEMO_STEP: &[u8] = include_bytes!("../../mantis-core/tests/fixtures/solid_column_hole.step");

/// Command-line options (also used for automated screenshots).
#[derive(Default, Clone)]
pub struct StartOptions {
    pub model: Option<PathBuf>,
    pub material: Option<String>,
    pub screenshot: Option<PathBuf>,
    pub show_calibration: bool,
    pub layer: Option<usize>,
    /// Start with this manual print speed, mm/s.
    pub speed: Option<f64>,
    pub surface: bool,
    pub demo: bool,
    pub new_material: bool,
    /// Starting camera (yaw, pitch, zoom), used for screenshots.
    pub view: Option<(f32, f32, f32)>,
}

pub struct App {
    worker: Worker,
    settings: PrintSettings,
    requested: Option<PrintSettings>,

    mesh: Option<Arc<Mesh>>,
    display: Option<DisplayMesh>,
    model_name: String,
    model_path: Option<PathBuf>,
    last_model: Option<PathBuf>,
    loading: bool,

    /// Plan as the slicer made it (automatic speed).
    auto_plan: Option<PrintPlan>,
    /// Plan shown: `auto_plan`, or at the user's manual speed.
    plan: Option<PrintPlan>,
    /// Print speed set by the user, mm/s (None = automatic).
    manual_speed: Option<f64>,
    speed_text: String,
    editing_speed: bool,
    warp: Option<WarpMap>,
    warp_key: Option<(u64, WarpSettings, u64)>,
    warp_settings: WarpSettings,
    generation: u64,
    plan_seconds: f32,

    selected: usize,
    follow_smallest: bool,

    library: Option<MaterialLibrary>,
    materials: Vec<String>,
    material: Option<Material>,
    material_dirty: bool,
    new_open: bool,
    new_name: String,
    new_base: String,
    new_err: Option<String>,
    new_density: String,
    new_bulk: String,
    density_text: String,
    /// Silo shape: machine setting from silo.json, never shown in the UI.
    silo: Silo,
    confirm_delete: bool,
    confirm_clear: bool,
    worked_text: String,
    worked_speed_text: String,
    worked_note: String,

    cam: Camera,
    view: ViewOptions,
    show_calibration: bool,
    status: Option<(String, bool)>,
    needs_save: bool,

    screenshot: Option<PathBuf>,
    screenshot_frames: u32,
    shot_done: Arc<std::sync::atomic::AtomicBool>,
    start_layer: Option<usize>,
    start_view: Option<(f32, f32, f32)>,
    start_speed: Option<f64>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, opts: StartOptions) -> Self {
        theme::apply(&cc.egui_ctx);
        // Testing aid: MANTIS_ZOOM=1.5 mimics Windows display scaling.
        if let Some(z) = std::env::var("MANTIS_ZOOM").ok().and_then(|v| v.parse::<f32>().ok()) {
            cc.egui_ctx.set_zoom_factor(z);
        }
        let saved = persist::load();
        let materials_dir = saved.materials_dir.clone().or_else(persist::default_materials_dir);
        let wanted_material = opts.material.clone().or(saved.material.clone());
        let old_profile = saved.profile.clone();
        let mut app = Self {
            worker: Worker::start(cc.egui_ctx.clone()),
            settings: saved.settings.unwrap_or_default(),
            requested: None,
            mesh: None,
            display: None,
            model_name: String::new(),
            model_path: None,
            last_model: saved.last_model,
            loading: false,
            auto_plan: None,
            plan: None,
            manual_speed: opts.speed,
            speed_text: String::new(),
            editing_speed: false,
            warp: None,
            warp_key: None,
            warp_settings: saved.warp.clone().unwrap_or_default(),
            generation: 0,
            plan_seconds: 0.0,
            selected: 0,
            follow_smallest: true,
            library: None,
            materials: Vec::new(),
            material: None,
            material_dirty: false,
            new_open: false,
            new_name: String::new(),
            new_base: BUILTIN.into(),
            new_err: None,
            new_density: String::new(),
            new_bulk: String::new(),
            density_text: String::new(),
            silo: Silo::default(),
            confirm_delete: false,
            confirm_clear: false,
            worked_text: String::new(),
            worked_speed_text: String::new(),
            worked_note: String::new(),
            cam: Camera::iso(),
            view: ViewOptions { show_model: true, show_layers: true, show_warp: true },
            show_calibration: opts.show_calibration,
            status: None,
            needs_save: false,
            screenshot: opts.screenshot.clone(),
            screenshot_frames: 0,
            shot_done: Default::default(),
            start_layer: opts.layer,
            start_view: opts.view,
            start_speed: opts.speed,
        };
        if opts.surface {
            app.settings.model_type = ModelType::Surface;
        }
        if let Some(p) = persist::silo_path() {
            let (silo, err) = Silo::load_or_create(&p);
            app.silo = silo;
            if let Some(e) = err {
                app.status = Some((e, true));
            }
        }
        app.open_library(materials_dir, wanted_material);
        app.migrate_old_results(old_profile);
        app.new_open = opts.new_material;
        if let Some(m) = opts.model {
            app.open_model(m);
        } else if opts.demo {
            app.open_demo();
        }
        app
    }

    // ---------- actions ----------

    fn open_model(&mut self, path: PathBuf) {
        self.loading = true;
        self.status = None;
        self.worker.send(Job::Load(path));
    }

    fn open_demo(&mut self) {
        self.loading = true;
        self.worker.send(Job::LoadBytes { name: "demo_column_with_hole.step".into(), bytes: DEMO_STEP.to_vec() });
    }

    // ---------- materials ----------

    fn open_library(&mut self, dir: Option<PathBuf>, select: Option<String>) {
        let Some(dir) = dir else {
            self.status = Some(("No folder available for the material library".into(), true));
            return;
        };
        match MaterialLibrary::open(&dir) {
            Ok(lib) => {
                self.library = Some(lib);
                self.refresh_materials();
                let name = select
                    .filter(|n| self.materials.iter().any(|m| m == n))
                    .unwrap_or_else(|| BUILTIN.to_string());
                self.select_material(&name);
            }
            Err(e) => self.status = Some((e, true)),
        }
    }

    fn refresh_materials(&mut self) {
        self.materials = self.library.as_ref().map(|l| l.list()).unwrap_or_default();
    }

    fn select_material(&mut self, name: &str) {
        self.flush_material();
        let Some(lib) = &self.library else { return };
        match lib.load(name) {
            Ok(m) => {
                self.density_text.clear();
                self.material = Some(m);
                self.needs_save = true;
            }
            Err(e) => self.status = Some((e, true)),
        }
    }

    /// Write the current material's sheet if it changed.
    fn flush_material(&mut self) {
        if !self.material_dirty {
            return;
        }
        self.material_dirty = false;
        if let (Some(lib), Some(m)) = (&self.library, &self.material)
            && let Err(e) = lib.save(m)
        {
            self.status = Some((format!("Could not save material {}: {e}", m.name), true));
        }
    }

    fn create_material(&mut self) {
        let Some(lib) = &self.library else { return };
        let Some(density) = parse_num(&self.new_density) else {
            self.new_err = Some("Enter the material's density (g/cm³)".into());
            return;
        };
        let bulk = if self.new_bulk.trim().is_empty() {
            None
        } else {
            match parse_num(&self.new_bulk) {
                Some(b) => Some(b),
                None => {
                    self.new_err = Some("Bulk density must be a number (or leave it blank)".into());
                    return;
                }
            }
        };
        match lib.create(&self.new_name, &self.new_base, density, bulk) {
            Ok(m) => {
                let name = m.name.clone();
                self.status = Some((format!("Created {name}, starting from {} data", self.new_base), false));
                self.new_open = false;
                self.new_err = None;
                self.new_name.clear();
                self.new_density.clear();
                self.new_bulk.clear();
                self.refresh_materials();
                self.select_material(&name);
            }
            Err(e) => self.new_err = Some(e),
        }
    }

    fn delete_material(&mut self) {
        let Some(name) = self.material.as_ref().map(|m| m.name.clone()) else { return };
        let Some(lib) = &self.library else { return };
        match lib.delete(&name) {
            Ok(()) => {
                self.material_dirty = false;
                self.material = None;
                self.status = Some((format!("Deleted {name} (moved to the 'deleted' folder)"), false));
                self.refresh_materials();
                self.select_material(BUILTIN);
            }
            Err(e) => self.status = Some((e, true)),
        }
    }

    /// Add measured rows from a spreadsheet to the current material.
    fn add_rows_from_sheet(&mut self, path: &Path) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut tmp = ExtruderProfile::new("import", "");
        let r = if name.to_lowercase().ends_with(".csv") {
            std::fs::read_to_string(path).map_err(|e| e.to_string()).and_then(|t| tmp.import_csv(&t).map_err(|e| e.to_string()))
        } else {
            tmp.import_spreadsheet(path).map_err(|e| e.to_string())
        };
        match (r, &mut self.material) {
            (Ok(_), Some(m)) => {
                let n = tmp.points.len();
                m.profile.points.extend(tmp.points);
                self.material_dirty = true;
                self.status = Some((format!("Added {n} measured rows from {name} to {}", m.name), false));
            }
            (Err(e), _) => self.status = Some((format!("Could not read {name}: {e}"), true)),
            (Ok(_), None) => {}
        }
    }

    /// v0.3 kept one loaded sheet plus print results in the settings file.
    /// Move those print results into PPGF so nothing is lost.
    fn migrate_old_results(&mut self, old: Option<ExtruderProfile>) {
        let Some(old) = old else { return };
        let results: Vec<_> = old.points.into_iter().filter(|p| p.source == PointSource::Field).collect();
        if results.is_empty() {
            self.needs_save = true;
            return;
        }
        let Some(lib) = &self.library else { return };
        if let Ok(mut ppgf) = lib.load(BUILTIN) {
            let n = results.len();
            ppgf.profile.points.extend(results);
            if lib.save(&ppgf).is_ok() {
                self.status = Some((format!("Moved {n} earlier print result(s) into {BUILTIN}"), false));
                if self.material.as_ref().map(|m| m.name == BUILTIN).unwrap_or(false) {
                    self.material = Some(ppgf);
                }
            }
        }
        self.needs_save = true;
    }

    /// The installer puts "User Guide.html" next to the program.
    fn open_user_guide(&mut self) {
        let guide = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("User Guide.html")));
        match guide {
            Some(g) if g.exists() => Self::open_folder(&g),
            _ => self.status = Some(("User guide not found next to the program. It is in docs/USER_GUIDE.html in the source.".into(), true)),
        }
    }

    fn open_folder(path: &Path) {
        #[cfg(windows)]
        let cmd = "explorer";
        #[cfg(target_os = "macos")]
        let cmd = "open";
        #[cfg(all(unix, not(target_os = "macos")))]
        let cmd = "xdg-open";
        let _ = std::process::Command::new(cmd).arg(path).spawn();
    }

    fn pick_model(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("CAD model", &["step", "stp", "STEP", "STP", "stl", "STL"])
            .set_title("Import CAD model")
            .pick_file()
        {
            self.open_model(p);
        }
    }

    fn pick_rows_sheet(&mut self) {
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Calibration sheet", &["xlsx", "xls", "ods", "csv"])
            .set_title("Add measured rows to this material")
            .pick_file()
        {
            self.add_rows_from_sheet(&p);
        }
    }

    fn save_state(&mut self) {
        let s = Saved {
            settings: Some(self.settings.clone()),
            profile: None,
            sheet_name: None,
            material: self.material.as_ref().map(|m| m.name.clone()),
            materials_dir: self.library.as_ref().map(|l| l.dir.clone()),
            last_model: self.model_path.clone().or(self.last_model.clone()),
            warp: Some(self.warp_settings.clone()),
        };
        if let Err(e) = persist::save(&s) {
            self.status = Some((format!("Could not save settings: {e}"), true));
        }
    }

    fn poll_worker(&mut self) {
        while let Ok(msg) = self.worker.rx.try_recv() {
            match msg {
                Msg::Loaded { name, path, mesh, seconds } => {
                    self.loading = false;
                    self.display = Some(DisplayMesh::new(&mesh));
                    self.mesh = Some(mesh);
                    self.model_name = name;
                    if path.is_some() {
                        self.model_path = path;
                        self.needs_save = true;
                    }
                    self.plan = None;
                    self.auto_plan = None;
                    self.warp = None;
                    self.manual_speed = self.start_speed.take();
                    self.editing_speed = false;
                    self.requested = None;
                    self.follow_smallest = true;
                    self.cam = match self.start_view {
                        Some((yaw, pitch, zoom)) => Camera { yaw, pitch, zoom, pan: egui::Vec2::ZERO },
                        None => Camera::iso(),
                    };
                    self.status = Some((format!("Model loaded in {seconds:.1} s"), false));
                }
                Msg::LoadFailed(e) => {
                    self.loading = false;
                    self.status = Some((e, true));
                }
                Msg::Planned { generation, plan, seconds } => {
                    if generation == self.generation {
                        self.plan_seconds = seconds;
                        let n = plan.layers.len();
                        if let Some(l) = self.start_layer.take() {
                            self.selected = l.saturating_sub(1).min(n.saturating_sub(1));
                            self.follow_smallest = false;
                        } else if self.follow_smallest {
                            self.selected = plan.reference_layer.unwrap_or(0);
                        } else {
                            self.selected = self.selected.min(n.saturating_sub(1));
                        }
                        self.auto_plan = Some(*plan);
                        self.apply_speed();
                    }
                }
            }
        }
        // Re-plan whenever the settings change.
        if let Some(mesh) = &self.mesh
            && self.requested.as_ref() != Some(&self.settings)
        {
            self.generation += 1;
            self.requested = Some(self.settings.clone());
            self.worker.send(Job::Plan { mesh: mesh.clone(), settings: self.settings.clone(), generation: self.generation });
        }
    }

    fn planning(&self) -> bool {
        self.mesh.is_some() && self.auto_plan.as_ref().map(|p| p.settings != self.settings).unwrap_or(true)
    }

    /// Rebuild the shown plan from the sliced plan and the manual speed.
    /// No re-slicing: only times, flow and travel speed change.
    fn apply_speed(&mut self) {
        self.plan = self.auto_plan.as_ref().map(|p| match self.manual_speed {
            Some(v) if p.reference_layer.is_some() => p.with_manual_speed(v),
            _ => p.clone(),
        });
    }

    fn set_manual_speed(&mut self, v: Option<f64>) {
        self.manual_speed = v.filter(|v| v.is_finite() && *v > 0.0);
        self.editing_speed = false;
        self.apply_speed();
    }

    /// Recompute the warp map when the plan, warp settings or the material's
    /// warp factor change.
    fn refresh_warp(&mut self) {
        let factor = self.material.as_ref().map(|m| m.warp_factor).unwrap_or(1.0);
        let key = (self.generation, self.warp_settings.clone(), factor.to_bits());
        if self.auto_plan.is_none() {
            self.warp = None;
            self.warp_key = None;
            return;
        }
        if self.warp_key.as_ref() == Some(&key) {
            return;
        }
        self.warp = self.auto_plan.as_ref().and_then(|p| warp_map(p, &self.warp_settings, factor));
        self.warp_key = Some(key);
    }

    fn remove_model(&mut self) {
        self.generation += 1; // ignore any slicing still running
        self.mesh = None;
        self.display = None;
        self.plan = None;
        self.auto_plan = None;
        self.warp = None;
        self.warp_key = None;
        self.manual_speed = None;
        self.editing_speed = false;
        self.requested = None;
        self.model_name.clear();
        self.model_path = None;
        self.selected = 0;
        self.follow_smallest = true;
        self.status = Some(("Model removed".into(), false));
    }

    fn material_need(&self) -> Option<MaterialNeed> {
        let plan = self.plan.as_ref()?;
        plan.reference_layer?;
        let m = self.material.as_ref()?;
        Some(material_need(plan.printed_volume_mm3(), m.density()?, m.bulk_density()?, &self.silo))
    }

    fn suggestion(&self) -> Option<mantis_core::Suggestion> {
        let plan = self.plan.as_ref()?;
        self.material.as_ref()?.profile.suggest(plan.flow_mm3_s).ok()
    }

    // ---------- panels ----------

    fn header(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            logo_mark(ui);
            ui.label(RichText::new("Mantis Pre-Check").family(theme::title()).size(21.0));
            ui.add_space(14.0);
            if let Some(d) = &self.display {
                let s = (d.max.x - d.min.x, d.max.y - d.min.y, d.max.z - d.min.z);
                ui.label(RichText::new(&self.model_name).family(theme::semibold()).size(14.0));
                ui.label(num(format!("{:.0} × {:.0} × {:.0} mm", s.0, s.1, s.2), 14.0).color(theme::MUTED));
                if remove_button(ui).clicked() {
                    self.remove_model();
                }
            }
            if self.loading || self.planning() {
                ui.spinner();
                ui.label(muted(if self.loading { "Loading model…" } else { "Slicing…" }));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Help").on_hover_text("Open the user guide").clicked() {
                    self.open_user_guide();
                }
                if ui.button("Extruder calibration…").clicked() {
                    self.show_calibration = true;
                }
                if let Some((msg, err)) = &self.status {
                    let c = if *err { theme::ERR } else { theme::MUTED };
                    ui.add(egui::Label::new(RichText::new(msg).size(12.5).color(c)).truncate());
                }
            });
        });
    }

    fn inputs(&mut self, ui: &mut egui::Ui) {
        // 1. MODEL
        section(ui, "1  Model");
        ui.horizontal(|ui| {
            // Before a model is loaded the import button is filled and
            // pulses, so a new user sees where to start.
            // The import button is always the main (filled) button.
            let fresh = self.mesh.is_none() && !self.loading;
            let stroke = if fresh {
                let t = ui.input(|i| i.time) as f32;
                let glow = 0.5 + 0.5 * (t * 3.0).sin();
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
                // Colour only: a changing stroke width would change the
                // button size every frame and make the panel jitter.
                egui::Stroke::new(3.0, theme::ACCENT_HI.gamma_multiply(0.2 + 0.8 * glow))
            } else {
                egui::Stroke::new(3.0, Color32::TRANSPARENT)
            };
            let label = if fresh { "Import part (STEP / STL)…" } else { "Import another part…" };
            let import = egui::Button::new(RichText::new(label).strong().color(Color32::WHITE)).fill(theme::BUTTON).stroke(stroke);
            let r = ui.add_sized([ui.available_width() * 0.62, 40.0], import);
            if fresh {
                r.clone().on_hover_text("Start here: open your CAD file");
            }
            if r.clicked() {
                self.pick_model();
            }
            if ui.add_sized([ui.available_width(), 40.0], egui::Button::new("Demo part")).clicked() {
                self.open_demo();
            }
        });
        if self.mesh.is_none()
            && let Some(last) = self.last_model.clone()
        {
            let name = last.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            if ui.link(format!("Reopen {name}")).clicked() {
                self.open_model(last);
            }
        }
        if self.mesh.is_some() {
            // A right-to-left layout straight in a vertical panel takes all
            // the remaining height, so keep it inside a horizontal row.
            ui.horizontal(|ui| {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if remove_button(ui).clicked() {
                        self.remove_model();
                    }
                    ui.add(egui::Label::new(RichText::new(&self.model_name).size(13.5).color(theme::MUTED)).truncate())
                        .on_hover_text(&self.model_name);
                });
            });
        } else {
            ui.label(muted("Start here: import your CAD file, or drop it onto the window."));
        }
        ui.add_space(2.0);
        ui.columns(2, |c| {
            let solid = self.settings.model_type == ModelType::Solid;
            if seg_button(&mut c[0], "Solid", solid).clicked() {
                self.settings.model_type = ModelType::Solid;
            }
            if seg_button(&mut c[1], "Surface", !solid).clicked() {
                self.settings.model_type = ModelType::Surface;
            }
        });
        ui.label(muted(match self.settings.model_type {
            ModelType::Solid => "Solid: the bead runs inside the model, offset by half the bead width.",
            ModelType::Surface => "Surface: the bead is centred on the surface line.",
        }));

        // 2. BEAD
        section(ui, "2  Bead");
        egui::Grid::new("bead").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
            ui.label("Bead width");
            ui.add(egui::DragValue::new(&mut self.settings.bead_width_mm).range(0.5..=500.0).speed(0.1).suffix(" mm").max_decimals(2));
            ui.end_row();
            ui.label("Bead height");
            ui.add(egui::DragValue::new(&mut self.settings.bead_height_mm).range(0.2..=200.0).speed(0.1).suffix(" mm").max_decimals(2));
            ui.end_row();
        });
        ui.label(muted("Bead height = layer height."));

        // 3. LAYER TIME
        section(ui, "3  Layer time");
        let mut minutes = self.settings.target_layer_time_s / 60.0;
        ui.spacing_mut().slider_width = ui.available_width() - 90.0;
        ui.add(egui::Slider::new(&mut minutes, 0.5..=5.0).step_by(0.1).suffix(" min").fixed_decimals(1));
        if (minutes * 60.0 - self.settings.target_layer_time_s).abs() > 1e-9 {
            self.settings.target_layer_time_s = (minutes * 60.0 * 10.0).round() / 10.0;
        }
        ui.horizontal(|ui| {
            ui.label(muted("For the smallest layer; larger layers take longer."));
        });
        if (self.settings.target_layer_time_s - 90.0).abs() > 1e-9 && ui.link("Reset to 1.5 min").clicked() {
            self.settings.target_layer_time_s = 90.0;
        }

        // 4. MATERIAL
        section(ui, "4  Material");
        let current = self.material.as_ref().map(|m| m.name.clone()).unwrap_or_default();
        let mut pick: Option<String> = None;
        egui::ComboBox::from_id_salt("material")
            .selected_text(RichText::new(&current).strong())
            .width(ui.available_width() - 8.0)
            .show_ui(ui, |ui| {
                for n in &self.materials {
                    if ui.selectable_label(*n == current, n).clicked() && *n != current {
                        pick = Some(n.clone());
                    }
                }
            });
        if let Some(n) = pick {
            self.select_material(&n);
        }
        if let Some(m) = &self.material {
            let p = &m.profile;
            let own = p.count(PointSource::Field);
            let line = match (&m.based_on, p.uses_inherited()) {
                (Some(b), true) => format!("Using {b} data + {own} print result(s). Own data takes over after results at {} flows ({} so far).", p.drop_inherited_after, p.own_result_flows()),
                (Some(b), false) => format!("Own data: {own} print result(s). {b} data no longer used."),
                (None, _) => format!("{} measured rows + {own} print result(s).", p.count(PointSource::Sheet)),
            };
            ui.label(muted(line));
        }
        let mut density_changed = false;
        if let Some(m) = &mut self.material {
            egui::Grid::new("density").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                ui.label("Density");
                match m.density_g_cm3 {
                    Some(ref mut d) => {
                        density_changed |= ui.add(egui::DragValue::new(d).range(0.05..=25.0).speed(0.005).suffix(" g/cm³").max_decimals(3)).changed();
                    }
                    None => {
                        let r = ui.add(egui::TextEdit::singleline(&mut self.density_text).hint_text("g/cm³ needed").desired_width(110.0));
                        if (r.lost_focus() || ui.button("Set").clicked())
                            && let Some(d) = parse_num(&self.density_text).filter(|d| validate_density(*d).is_ok())
                        {
                            m.density_g_cm3 = Some(d);
                            self.density_text.clear();
                            density_changed = true;
                        }
                    }
                }
                ui.end_row();
                ui.label("Bulk density");
                let mut est = m.bulk_is_estimated();
                let mut bulk = m.bulk_density().unwrap_or(0.0);
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!est && m.density().is_some(), |ui| {
                        if ui.add(egui::DragValue::new(&mut bulk).range(0.05..=25.0).speed(0.005).suffix(" g/cm³").max_decimals(3)).changed() {
                            m.bulk_density_g_cm3 = Some(bulk);
                            density_changed = true;
                        }
                    });
                    if ui.checkbox(&mut est, "auto").on_hover_text("Pellets in the silo: half the solid density").changed() {
                        m.bulk_density_g_cm3 = if est { None } else { m.density().map(|d| d * 0.5) };
                        density_changed = true;
                    }
                });
                ui.end_row();
            });
            if m.density().is_none() {
                ui.label(RichText::new("Enter this material's density to see how much to load in the silo.").size(12.5).color(theme::WARN));
            }
        }
        if density_changed {
            self.material_dirty = true;
        }
        ui.horizontal(|ui| {
            if ui.button("New material…").clicked() {
                self.new_open = true;
                self.new_err = None;
                self.new_base = if self.materials.iter().any(|m| m == BUILTIN) { BUILTIN.into() } else { current.clone() };
            }
            if self.material.is_some() && ui.button("View line").clicked() {
                self.show_calibration = true;
            }
        });

        // 5. INSPECT LAYER
        section(ui, "5  Inspect layer");
        if let Some(plan) = &self.plan {
            let n = plan.layers.len();
            if n > 0 {
                let mut layer_no = self.selected + 1;
                ui.spacing_mut().slider_width = ui.available_width() - 110.0;
                if ui.add(egui::Slider::new(&mut layer_no, 1..=n).text(format!("/ {n}"))).changed() {
                    self.selected = layer_no - 1;
                    self.follow_smallest = false;
                }
                if let Some(r) = plan.reference_layer
                    && ui.link(format!("Jump to smallest layer ({})", r + 1)).clicked()
                {
                    self.selected = r;
                    self.follow_smallest = true;
                }
                ui.label(muted("Tip: Up and Down arrow keys step through layers."));
            }
        } else {
            ui.label(muted("Load a model first."));
        }
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.view.show_model, "Show model");
            ui.checkbox(&mut self.view.show_layers, "Show layers");
        });

        // 6. WHAT WORKED
        ui.add_space(4.0);
        ui.separator();
        section(ui, "6  After the print: what worked?");
        let can_record = self.plan.as_ref().map(|p| p.print_speed_mm_s > 0.0).unwrap_or(false) && self.material.is_some();
        ui.add_enabled_ui(can_record, |ui| {
            // Both values as run on the machine. A blank print speed means
            // the speed shown in the results.
            let plan_speed = self.plan.as_ref().map(|p| p.print_speed_mm_s).unwrap_or(0.0);
            let ext_hint = self.suggestion().map(|s| format!("{:.2}", s.extruder_speed)).unwrap_or_default();
            let w = (ui.available_width() - 130.0).max(80.0);
            egui::Grid::new("worked").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Print speed (mm/s)");
                ui.add(egui::TextEdit::singleline(&mut self.worked_speed_text).hint_text(format!("{plan_speed:.2}")).desired_width(w));
                ui.end_row();
                ui.label("Extruder speed");
                ui.add(egui::TextEdit::singleline(&mut self.worked_text).hint_text(ext_hint).desired_width(w));
                ui.end_row();
            });
            ui.add(egui::TextEdit::singleline(&mut self.worked_note).hint_text("Note (optional)").desired_width(ui.available_width() - 8.0));
            let speed = if self.worked_speed_text.trim().is_empty() { Some(plan_speed) } else { parse_num(&self.worked_speed_text).filter(|v| *v > 0.0) };
            let value = parse_num(&self.worked_text);
            match speed {
                Some(v) => {
                    let flow = v * self.settings.bead_width_mm * self.settings.bead_height_mm;
                    ui.label(muted(format!("Saves as {v:.2} mm/s, flow {flow:.0} mm³/s. Leave print speed blank to use the results speed.")));
                }
                None => {
                    ui.label(RichText::new("Print speed must be a number above 0").size(12.5).color(theme::ERR));
                }
            }
            if ui.add_enabled(value.is_some() && speed.is_some(), egui::Button::new(RichText::new("Save and refine line").strong()).min_size(egui::vec2(ui.available_width() - 8.0, 34.0))).clicked()
                && let (Some(v), Some(sp), Some(m)) = (value, speed, &mut self.material)
            {
                m.profile.add_field_result(sp, self.settings.bead_width_mm, self.settings.bead_height_mm, v, self.worked_note.trim());
                self.status = Some((format!("Saved to {}: {sp:.2} mm/s → extruder {v}", m.name), false));
                self.material_dirty = true;
                self.worked_text.clear();
                self.worked_speed_text.clear();
                self.worked_note.clear();
                self.needs_save = true;
            }
        });
        if !can_record {
            ui.label(muted("Needs a model and a material."));
        }
        ui.add_space(6.0);
        ui.label("Did the base lift?");
        let mut base = None;
        ui.add_enabled_ui(can_record, |ui| {
            ui.columns(3, |c| {
                if c[0].add_sized([c[0].available_width(), 28.0], egui::Button::new("No")).clicked() {
                    base = Some(BaseResult::NoLift);
                }
                if c[1].add_sized([c[1].available_width(), 28.0], egui::Button::new("A little")).clicked() {
                    base = Some(BaseResult::SomeLift);
                }
                if c[2].add_sized([c[2].available_width(), 28.0], egui::Button::new("Badly")).clicked() {
                    base = Some(BaseResult::BadLift);
                }
            });
        });
        if let (Some(r), Some(m)) = (base, &mut self.material) {
            m.record_base_result(r);
            self.material_dirty = true;
            self.status = Some((format!("Saved to {}: warp factor now {:.2}", m.name, m.warp_factor), false));
        }
        if let Some(m) = &self.material {
            ui.label(muted(format!("Adjusts {}'s warp risk (factor {:.2}).", m.name, m.warp_factor)));
        }

        // Advanced
        ui.add_space(6.0);
        egui::CollapsingHeader::new(RichText::new("Machine limits & advanced").size(13.0)).show(ui, |ui| {
            egui::Grid::new("adv").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                ui.label("Min print speed");
                ui.add(egui::DragValue::new(&mut self.settings.limits.min_speed_mm_s).range(0.1..=1000.0).speed(0.5).suffix(" mm/s"));
                ui.end_row();
                ui.label("Max print speed");
                ui.add(egui::DragValue::new(&mut self.settings.limits.max_speed_mm_s).range(1.0..=5000.0).speed(1.0).suffix(" mm/s"));
                ui.end_row();
                ui.label("Travel speed");
                ui.add(egui::DragValue::new(&mut self.settings.travel_speed_factor).range(1.0..=5.0).speed(0.05).prefix("× ").max_decimals(2));
                ui.end_row();
                if let Some(m) = &mut self.material {
                    ui.label("Print result weight");
                    if ui.add(egui::DragValue::new(&mut m.profile.field_weight).range(1.0..=20.0).speed(0.1).prefix("× ")).changed() {
                        self.material_dirty = true;
                    }
                    ui.end_row();
                    if m.based_on.is_some() {
                        ui.label("Own data after");
                        if ui.add(egui::DragValue::new(&mut m.profile.drop_inherited_after).range(0..=20).suffix(" flows")).changed() {
                            self.material_dirty = true;
                        }
                        ui.end_row();
                    }
                }
            });
            ui.add_space(4.0);
            egui::Grid::new("warp_adv").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                let w = &mut self.warp_settings;
                let mut ch = false;
                ui.label("Base height (warp)");
                ch |= ui.add(egui::DragValue::new(&mut w.base_height_mm).range(3.0..=500.0).speed(1.0).suffix(" mm")).changed();
                ui.end_row();
                ui.label("Max tab spacing");
                ch |= ui.add(egui::DragValue::new(&mut w.max_tab_spacing_mm).range(50.0..=5000.0).speed(5.0).suffix(" mm")).changed();
                ui.end_row();
                ui.label("Min tab spacing");
                ch |= ui.add(egui::DragValue::new(&mut w.min_tab_spacing_mm).range(10.0..=2000.0).speed(5.0).suffix(" mm")).changed();
                ui.end_row();
                if ch {
                    w.min_tab_spacing_mm = w.min_tab_spacing_mm.min(w.max_tab_spacing_mm);
                    self.needs_save = true;
                }
            });
            ui.label(muted("Base height: layers up to this height are coloured by warp risk. Tabs are placed at the riskiest points, at least the min spacing apart, and so that no edge goes longer than the max spacing without one."));
            ui.label(muted("Travel speed is a multiple of the print speed. Print result weight: how much one 'what worked' value counts versus one data row. Own data after: a new material stops using its base material's data once it has print results at this many different flows (0 = never). Weights are saved per material."));
            ui.add_space(4.0);
            ui.label("Materials folder");
            if let Some(lib) = &self.library {
                ui.label(num(lib.dir.display().to_string(), 11.5).color(theme::MUTED));
            }
            ui.horizontal(|ui| {
                if ui.button("Open folder").clicked()
                    && let Some(lib) = &self.library
                {
                    Self::open_folder(&lib.dir);
                }
                if ui.button("Change…").on_hover_text("Point several PCs at one shared folder to share materials").clicked()
                    && let Some(dir) = rfd::FileDialog::new().set_title("Materials folder").pick_folder()
                {
                    self.flush_material();
                    let name = self.material.as_ref().map(|m| m.name.clone());
                    self.open_library(Some(dir), name);
                }
            });
        });
    }

    /// "Set on the machine": print speed (automatic, or typed in by the
    /// user) and extruder speed side by side, the two numbers the operator
    /// copies. Everything else follows the shown print speed.
    fn machine_numbers(&mut self, ui: &mut egui::Ui) {
        let Some(plan) = &self.plan else { return };
        let (v, travel, flow) = (plan.print_speed_mm_s, plan.travel_speed_mm_s, plan.flow_mm3_s);
        let auto = self.auto_plan.as_ref().map(|p| p.print_speed_mm_s).unwrap_or(v);
        let manual = self.manual_speed.is_some();
        let sug = self.suggestion();
        let mut action: Option<Option<f64>> = None;
        let mut start_edit = false;
        if manual && self.speed_text.is_empty() {
            self.speed_text = format!("{v:.2}");
        }
        let editing = self.editing_speed || manual;

        // Two tiles joined by a hairline, as in the mockup.
        egui::Frame::new().fill(theme::BORDER).corner_radius(6).inner_margin(egui::Margin::same(1)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 1.0;
            ui.columns(2, |c| {
                tile(&mut c[0], |ui| {
                    ui.label(muted(if manual { "Print speed · yours" } else { "Print speed" }));
                    if editing {
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut self.speed_text)
                                .font(egui::FontId::new(34.0, theme::title()))
                                .text_color(theme::ACCENT)
                                .desired_width(ui.available_width()),
                        );
                        if self.editing_speed && !r.has_focus() && !r.lost_focus() && self.speed_text == format!("{v:.2}") {
                            r.request_focus();
                        }
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if (enter || (r.lost_focus() && !self.editing_speed))
                            && let Some(n) = parse_num(&self.speed_text)
                            && n > 0.0
                        {
                            action = Some(Some(n));
                        }
                    } else {
                        ui.label(num(format!("{v:.2}"), 46.0).color(theme::ACCENT));
                    }
                    ui.label(muted("mm/s"));
                });
                tile(&mut c[1], |ui| {
                    ui.label(muted("Extruder speed"));
                    match &sug {
                        Some(s) => {
                            ui.label(num(format!("{:.2}", s.extruder_speed), 46.0));
                            ui.label(muted(format!("± {:.2}", s.uncertainty)));
                        }
                        None => {
                            ui.label(num("--", 46.0).color(theme::MUTED));
                            ui.label(muted("Pick a material"));
                        }
                    }
                });
            });
        });
        if let Some(s) = &sug
            && s.extrapolated
        {
            check_row(ui, theme::WARN_DOT, "Flow is outside this material's data range (extrapolated).");
        }
        ui.label(muted(format!(
            "{:.0} mm/min. Travel at {:.2} mm/s. Flow {:.0} mm³/s = {:.2} × {} × {}.",
            v * 60.0,
            travel,
            flow,
            v,
            fmt_num(self.settings.bead_width_mm),
            fmt_num(self.settings.bead_height_mm)
        )));
        ui.horizontal(|ui| {
            if self.editing_speed {
                if ui.button("Apply").clicked()
                    && let Some(n) = parse_num(&self.speed_text)
                    && n > 0.0
                {
                    action = Some(Some(n));
                }
                if ui.link("Cancel").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.editing_speed = false;
                }
            } else if manual {
                if ui.link("Use automatic").on_hover_text("Back to the speed from the smallest layer").clicked() {
                    action = Some(None);
                }
                ui.label(muted(format!(
                    "Automatic: {auto:.2} mm/s ({})",
                    if v > auto { "you are faster" } else if v < auto { "you are slower" } else { "same" }
                )));
            } else if ui.link("Edit print speed").on_hover_text("Type in a print speed you know works").clicked() {
                start_edit = true;
            }
        });
        if start_edit {
            self.editing_speed = true;
            self.speed_text = format!("{v:.2}");
        }
        if let Some(a) = action {
            self.set_manual_speed(a);
            if let Some(p) = &self.plan {
                self.speed_text = format!("{:.2}", p.print_speed_mm_s);
            }
        }
        if !self.editing_speed && !manual {
            self.speed_text = format!("{v:.2}");
        }
    }

    fn results(&mut self, ui: &mut egui::Ui) {
        heading(ui, "Set on the machine");
        let Some(plan) = &self.plan else {
            ui.add_space(8.0);
            ui.label(muted("Results appear here after a model is loaded."));
            return;
        };
        if plan.reference_layer.is_none() {
            ui.label(RichText::new("Nothing to print: no layers found.").color(theme::ERR));
            return;
        }
        self.machine_numbers(ui);
        let Some(plan) = &self.plan else { return };
        let sug = self.suggestion();
        ui.add_space(2.0);
        ui.separator();
        egui::Grid::new("summary").num_columns(2).spacing([16.0, 8.0]).show(ui, |ui| {
            let row = |ui: &mut egui::Ui, k: &str, v: String| {
                ui.label(muted(k).size(14.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(v).family(theme::semibold()).size(14.5));
                });
                ui.end_row();
            };
            row(ui, "Layer time", format!("{:.1}–{:.1} min", plan.min_layer_time_s / 60.0, plan.max_layer_time_s / 60.0));
            row(ui, "Total print", fmt_duration(plan.total_time_s));
            row(ui, "Layers", format!("{} at {} mm", plan.layers.len(), fmt_num(self.settings.bead_height_mm)));
        });
        ui.separator();

        let r = plan.reference_layer.unwrap();
        let rl = &plan.layers[r];
        section(ui, "Smallest cross-section (sets the speed)");
        ui.label(num(format!("Layer {} of {} · z {:.1} mm", r + 1, plan.layers.len(), rl.z_mm), 13.0));
        ui.label(num(format!("Print {:.0} mm · travel {:.0} mm", rl.path.print_length_mm, rl.path.travel_length_mm), 13.0));

        if let Some(l) = plan.layers.get(self.selected) {
            section(ui, &format!("Selected layer {}", self.selected + 1));
            ui.label(num(format!("z {:.1} mm", l.z_mm), 13.0));
            ui.label(num(format!("Print {:.0} mm · travel {:.0} mm", l.path.print_length_mm, l.path.travel_length_mm), 13.0));
            ui.label(num(format!("Layer time {:.2} min", l.layer_time_s / 60.0), 13.0));
        }

        if let Some(w) = &self.warp {
            section(ui, "Hold-down (base warp risk)");
            card(ui, |ui| {
                let (txt, col) = match w.level {
                    WarpLevel::High => ("High", theme::ERR),
                    WarpLevel::Medium => ("Medium", theme::WARN_DOT),
                    WarpLevel::Low => ("Low", theme::OK),
                };
                ui.horizontal(|ui| {
                    ui.label(muted("Warp risk"));
                    ui.label(RichText::new(txt).strong().color(col));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(num(format!("{}", w.tabs.len()), 22.0).strong());
                        ui.label(muted("tabs"));
                    });
                });
                ui.label(muted(format!(
                    "Red areas on the first {:.0} mm lift first. Red pins in the 3D view: where to screw tabs down.",
                    self.warp_settings.base_height_mm
                )));
            });
        }

        section(ui, "Checks");
        let mut speed_ok = true;
        for w in &plan.warnings {
            match w {
                PlanWarning::SpeedCappedAtMax { wanted_mm_s } => {
                    speed_ok = false;
                    check_row(ui, theme::WARN_DOT, format!("Needs {wanted_mm_s:.1} mm/s; capped at machine max"));
                }
                PlanWarning::SpeedRaisedToMin { wanted_mm_s } => {
                    speed_ok = false;
                    check_row(ui, theme::WARN_DOT, format!("Needs {wanted_mm_s:.1} mm/s; raised to machine min"));
                }
                PlanWarning::ManualSpeedOutsideLimits { min_mm_s, max_mm_s } => {
                    speed_ok = false;
                    check_row(ui, theme::ERR, format!("Your speed is outside the machine limits ({min_mm_s}–{max_mm_s} mm/s)"));
                }
                PlanWarning::LayerFasterThanTarget { layer, layer_time_s } => {
                    check_row(ui, theme::WARN_DOT, format!("Layer {} takes {:.2} min, under the {:.1} min target", layer + 1, layer_time_s / 60.0, self.settings.target_layer_time_s / 60.0));
                }
                _ => {}
            }
        }
        if speed_ok {
            check_row(ui, theme::OK, "Speed within machine limits");
        }
        match &sug {
            Some(s) if s.extrapolated => check_row(ui, theme::WARN_DOT, "Flow outside material data range"),
            Some(_) => check_row(ui, theme::OK, "Flow within material data range"),
            None => check_row(ui, theme::LAYER, "No material selected"),
        }
        let find = |f: fn(&PlanWarning) -> Option<usize>| plan.warnings.iter().find_map(f);
        match find(|w| if let PlanWarning::LayersWithThinFeatures { layers } = w { Some(layers.len()) } else { None }) {
            Some(n) => check_row(ui, theme::WARN_DOT, format!("Thinner than bead on {n} layer(s)")),
            None => check_row(ui, theme::OK, "No feature thinner than bead"),
        }
        match find(|w| if let PlanWarning::LayersWithOpenLoops { layers } = w { Some(layers.len()) } else { None }) {
            Some(n) => check_row(ui, theme::ERR, format!("Model has gaps on {n} layer(s)")),
            None => check_row(ui, theme::OK, "Every layer forms closed loops"),
        }
        match find(|w| if let PlanWarning::LayersWithTravel { layers } = w { Some(layers.len()) } else { None }) {
            Some(n) => check_row(ui, theme::WARN_DOT, format!("Travel moves on {n} layer(s)")),
            None => check_row(ui, theme::OK, "One continuous path per layer"),
        }
        if let Some(w) = &self.warp {
            match w.level {
                WarpLevel::High => check_row(ui, theme::ERR, format!("High warp risk at the base: hold down with {} tabs", w.tabs.len())),
                WarpLevel::Medium => check_row(ui, theme::WARN_DOT, format!("Some warp risk at the base: {} tabs suggested", w.tabs.len())),
                WarpLevel::Low => check_row(ui, theme::OK, "Low warp risk at the base"),
            }
        }
        match self.material_need() {
            Some(n) if !n.fits => check_row(ui, theme::ERR, format!("Needs {:.0} kg; silo holds {:.0} kg", n.load_mass_kg, n.capacity_kg)),
            Some(_) => check_row(ui, theme::OK, "Silo holds enough for the whole print"),
            None => {}
        }
        ui.add_space(6.0);
        ui.label(muted(format!(
            "{} layers · {:.1} m print · {:.1} m travel · sliced in {:.2} s",
            plan.layers.len(),
            plan.total_print_path_m,
            plan.total_travel_path_m,
            self.plan_seconds
        )));
    }

    fn silo_card(&mut self, ui: &mut egui::Ui) {
        section(ui, "Material in the silo");
        let need = self.material_need();
        let missing = if self.plan.as_ref().and_then(|p| p.reference_layer).is_none() {
            Some("Load a model to see how much material to load.")
        } else if self.material.is_none() {
            Some("Select a material.")
        } else if self.material.as_ref().and_then(|m| m.density()).is_none() {
            Some("Enter this material's density (left panel, 4  Material).")
        } else {
            None
        };
        card(ui, |ui| {
            let Some(n) = need else {
                ui.label(muted("Load at least"));
                ui.label(num("--", 30.0).color(theme::MUTED));
                ui.label(muted(missing.unwrap_or("")));
                return;
            };
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 64.0);
                    ui.label(muted("Load at least"));
                    ui.horizontal(|ui| {
                        let c = if n.fits { theme::ACCENT } else { theme::ERR };
                        ui.label(num(fmt_kg(n.load_mass_kg), 30.0).strong().color(c));
                        ui.label(muted("kg"));
                    });
                    ui.label(muted(format!("Part {} kg · {:.1} L printed", fmt_kg(n.printed_mass_kg), n.printed_volume_cm3 / 1000.0)));
                    let mut extra = vec![format!("{:.0} % margin", self.silo.safety_margin_pct)];
                    if self.silo.purge_kg > 0.0 {
                        extra.push("purge".into());
                    }
                    if n.reserve_mass_kg > 0.0 {
                        extra.push("the silo's bottom reserve".into());
                    }
                    ui.label(muted(format!("Includes {}", extra.join(", "))));
                });
                silo_gauge(ui, n.fill_fraction as f32, n.fits);
            });
            if n.fits {
                ui.label(muted(format!("Fills about {:.0} % of the silo.", n.fill_fraction * 100.0)));
            } else {
                ui.label(
                    RichText::new(format!(
                        "More than the silo holds ({} kg). Fill it, then top up about {} kg during the print.",
                        fmt_kg(n.capacity_kg),
                        fmt_kg(n.top_up_kg)
                    ))
                    .size(12.5)
                    .color(theme::ERR),
                );
            }
        });
    }

    fn warnings_strip(&self, ui: &mut egui::Ui) {
        let Some(plan) = &self.plan else { return };
        let mut lines: Vec<(Color32, Color32, String)> = Vec::new();
        for w in &plan.warnings {
            match w {
                PlanWarning::LayersWithTravel { layers } => {
                    let here = plan.layers.get(self.selected).map(|l| l.path.travel_length_mm).unwrap_or(0.0);
                    let sel = if here > 0.0 { format!(" ({here:.0} mm on this layer)") } else { String::new() };
                    lines.push((theme::WARN_BG, theme::WARN, format!("Holes or separate parts: {} layer(s) need travel moves{sel}. Travel moves are shown dashed.", layers.len())));
                }
                PlanWarning::LayersWithThinFeatures { layers } => lines.push((theme::WARN_BG, theme::WARN, format!("{} layer(s) have features thinner than the bead; those loops are left out.", layers.len()))),
                PlanWarning::LayersWithOpenLoops { layers } => lines.push((
                    theme::ERR_BG,
                    theme::ERR,
                    format!("The model is not closed on {} layer(s). If this is a surface model, switch to Surface.", layers.len()),
                )),
                _ => {}
            }
        }
        for (bg, fg, text) in lines {
            egui::Frame::new().fill(bg).stroke(egui::Stroke::new(1.0, fg.gamma_multiply(0.35))).corner_radius(4).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(text).size(14.0).color(fg));
            });
        }
    }

    fn viewer_toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("Iso").clicked() {
                self.cam = Camera::iso();
            }
            if ui.button("Front").clicked() {
                self.cam = Camera::front();
            }
            if ui.button("Top").clicked() {
                self.cam = Camera::top();
            }
            if ui.button("Fit").clicked() {
                self.cam.zoom = 1.0;
                self.cam.pan = egui::Vec2::ZERO;
            }
            ui.add_space(8.0);
            ui.checkbox(&mut self.view.show_warp, "Warp risk").on_hover_text("Colour the base layers by how likely they are to lift, and show tab positions");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Leave the legend out when the viewer is too narrow for it,
                // rather than drawing it over the view buttons.
                if ui.available_width() < 330.0 {
                    return;
                }
                legend(ui, theme::LAYER, false, "Other layers");
                legend(ui, theme::TRAVEL, true, "Travel (no print)");
                legend(ui, theme::ACCENT, false, &format!("Layer {}", self.selected + 1));
            });
        });
    }

    fn calibration_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_calibration;
        let current_flow = self.plan.as_ref().map(|p| p.flow_mm3_s);
        let mut changed = false;
        let (mut add_rows, mut delete, mut clear) = (false, false, false);
        let title = format!("Extruder calibration: {}", self.material.as_ref().map(|m| m.name.as_str()).unwrap_or("none"));
        let confirm_delete = &mut self.confirm_delete;
        let confirm_clear = &mut self.confirm_clear;
        egui::Window::new(title)
            .id(egui::Id::unique("mantis-calibration-window"))
            .open(&mut open)
            .default_size([800.0, 700.0])
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .resizable(true)
            .show(ctx, |ui| {
                let Some(m) = &mut self.material else {
                    ui.label("No material selected.");
                    return;
                };
                let p = &mut m.profile;
                let fit = p.fit();
                let base_fit = p.fit_sheet_only();
                match &fit {
                    Ok(f) => {
                        ui.label(num(format!("Current line:  extruder = {:.5} × flow {:+.3}   (R² {:.4}, {} points used)", f.slope, f.intercept, f.r_squared, p.points.iter().filter(|q| p.weight(q) > 0.0).count()), 13.0));
                    }
                    Err(e) => {
                        ui.label(RichText::new(format!("No line yet: {e}")).color(theme::ERR));
                    }
                }
                if let Ok(b) = &base_fit {
                    let label = if m.based_on.is_some() { format!("{} data only:", m.based_on.clone().unwrap_or_default()) } else { "Measured rows only:".into() };
                    ui.label(num(format!("{label} extruder = {:.5} × flow {:+.3}", b.slope, b.intercept), 13.0).color(theme::MUTED));
                }
                if let Some(b) = &m.based_on {
                    let msg = if p.uses_inherited() {
                        format!(
                            "Started from {b}. Its rows are used until this material has print results at {} different flows (now {}).",
                            p.drop_inherited_after,
                            p.own_result_flows()
                        )
                    } else {
                        format!("Started from {b}. This material now has enough of its own results, so {b} rows are no longer used.")
                    };
                    ui.label(muted(msg));
                }

                let used = |q: &mantis_core::extruder::CalPoint| p.weight(q) > 0.0;
                let pts_of = |src: PointSource, want_used: bool| -> Vec<[f64; 2]> {
                    p.points.iter().filter(|q| q.source == src && used(q) == want_used).map(|q| [q.flow_mm3_s, q.extruder_speed]).collect()
                };
                let sheet_pts = pts_of(PointSource::Sheet, true);
                let inh_used = pts_of(PointSource::Inherited, true);
                let inh_unused = pts_of(PointSource::Inherited, false);
                let field_pts = pts_of(PointSource::Field, true);
                let max_flow = p.points.iter().map(|q| q.flow_mm3_s).fold(0.0, f64::max).max(current_flow.unwrap_or(0.0)).max(1.0) * 1.1;
                let base_name = m.based_on.clone().map(|b| format!("{b} rows")).unwrap_or_else(|| "Base rows".into());
                egui_plot::Plot::new("calplot")
                    .height(260.0)
                    .x_axis_label("Volumetric flow (mm³/s)")
                    .y_axis_label("Extruder speed")
                    .legend(egui_plot::Legend::default())
                    .allow_scroll(false)
                    .show(ui, |pu| {
                        if let Ok(b) = &base_fit {
                            pu.line(egui_plot::Line::new("Base data only", vec![[0.0, b.intercept], [max_flow, b.predict(max_flow)]]).color(theme::MUTED).style(egui_plot::LineStyle::dashed_loose()));
                        }
                        if let Ok(f) = &fit {
                            pu.line(egui_plot::Line::new("Current line", vec![[0.0, f.intercept], [max_flow, f.predict(max_flow)]]).color(theme::ACCENT).width(2.5));
                        }
                        if !sheet_pts.is_empty() {
                            pu.points(egui_plot::Points::new("Measured rows", sheet_pts).radius(4.0).color(theme::MUTED).filled(true));
                        }
                        if !inh_used.is_empty() {
                            pu.points(egui_plot::Points::new(base_name.clone(), inh_used).radius(4.0).color(theme::MODEL).filled(true));
                        }
                        if !inh_unused.is_empty() {
                            pu.points(egui_plot::Points::new(format!("{base_name} (not used)"), inh_unused).radius(4.0).color(theme::LAYER).filled(false));
                        }
                        if !field_pts.is_empty() {
                            pu.points(egui_plot::Points::new("Print results", field_pts).radius(6.0).shape(egui_plot::MarkerShape::Diamond).color(theme::TRAVEL).filled(true));
                        }
                        if let Some(fl) = current_flow {
                            pu.vline(egui_plot::VLine::new("This part", fl).color(theme::ACCENT).style(egui_plot::LineStyle::dotted_dense()));
                        }
                    });

                ui.horizontal(|ui| {
                    if ui.button("Add measured rows from a sheet…").clicked() {
                        add_rows = true;
                    }
                    let n_field = p.count(PointSource::Field);
                    if *confirm_clear {
                        ui.label(RichText::new(format!("Remove all {n_field} print results?")).color(theme::ERR));
                        if ui.button("Yes, remove").clicked() {
                            clear = true;
                            *confirm_clear = false;
                        }
                        if ui.button("Cancel").clicked() {
                            *confirm_clear = false;
                        }
                    } else if ui.add_enabled(n_field > 0, egui::Button::new("Clear print results")).clicked() {
                        *confirm_clear = true;
                    }
                    if m.name != BUILTIN {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if *confirm_delete {
                                if ui.button("Cancel").clicked() {
                                    *confirm_delete = false;
                                }
                                if ui.button(RichText::new("Yes, delete").color(theme::ERR)).clicked() {
                                    delete = true;
                                    *confirm_delete = false;
                                }
                                ui.label(RichText::new(format!("Delete {}?", m.name)).color(theme::ERR));
                            } else if ui.button("Delete material").clicked() {
                                *confirm_delete = true;
                            }
                        });
                    }
                });
                ui.separator();
                let mut remove: Option<usize> = None;
                let weights: Vec<bool> = p.points.iter().map(|q| p.weight(q) > 0.0).collect();
                egui::ScrollArea::vertical().max_height(230.0).show(ui, |ui| {
                    egui::Grid::new("pts").striped(true).num_columns(9).spacing([14.0, 4.0]).show(ui, |ui| {
                        for h in ["Source", "Print mm/s", "W mm", "H mm", "Flow mm³/s", "Extruder", "Date", "Note", ""] {
                            ui.label(RichText::new(h).size(12.0).strong().color(theme::MUTED));
                        }
                        ui.end_row();
                        // Newest print results first, then base data.
                        let mut order: Vec<usize> = (0..p.points.len()).collect();
                        order.sort_by_key(|&k| (p.points[k].source != PointSource::Field, std::cmp::Reverse(k)));
                        for k in order {
                            let q = &p.points[k];
                            let (src, c) = match q.source {
                                PointSource::Sheet => ("Measured", theme::MUTED),
                                PointSource::Inherited => (if weights[k] { "Base" } else { "Base (not used)" }, theme::MUTED),
                                PointSource::Field => ("Print", theme::TRAVEL),
                            };
                            ui.label(RichText::new(src).color(c));
                            ui.label(num(fmt_num(q.print_speed_mm_s), 13.0));
                            ui.label(num(fmt_num(q.bead_width_mm), 13.0));
                            ui.label(num(fmt_num(q.bead_height_mm), 13.0));
                            ui.label(num(format!("{:.0}", q.flow_mm3_s), 13.0));
                            ui.label(num(format!("{:.3}", q.extruder_speed), 13.0));
                            ui.label(RichText::new(&q.date).size(12.5));
                            ui.label(RichText::new(&q.note).size(12.5));
                            if ui.small_button("Remove").clicked() {
                                remove = Some(k);
                            }
                            ui.end_row();
                        }
                    });
                });
                if let Some(k) = remove {
                    p.points.remove(k);
                    changed = true;
                }
                if clear {
                    p.points.retain(|q| q.source != PointSource::Field);
                    changed = true;
                }
            });
        self.show_calibration = open;
        if changed {
            self.material_dirty = true;
        }
        if add_rows {
            self.pick_rows_sheet();
        }
        if delete {
            self.delete_material();
        }
    }

    fn new_material_window(&mut self, ctx: &egui::Context) {
        if !self.new_open {
            return;
        }
        let mut open = true;
        let mut create = false;
        egui::Window::new("New material")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.set_width(360.0);
                ui.label("Name");
                let r = ui.add(egui::TextEdit::singleline(&mut self.new_name).hint_text("e.g. ASA-CF 20%").desired_width(340.0));
                // Focus the name box when the window opens, but let the user
                // move on to the density boxes.
                if ui.memory(|m| m.focused().is_none()) && self.new_name.is_empty() {
                    r.request_focus();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    create = true;
                }
                ui.add_space(4.0);
                ui.label("Start from the extruder data of");
                egui::ComboBox::from_id_salt("newbase").selected_text(&self.new_base).width(340.0).show_ui(ui, |ui| {
                    for n in &self.materials {
                        ui.selectable_value(&mut self.new_base, n.clone(), n);
                    }
                });
                ui.label(muted("The new material uses this data at first. As you save print results, its own data takes over."));
                ui.add_space(4.0);
                egui::Grid::new("newdens").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Density (g/cm³)");
                    ui.add(egui::TextEdit::singleline(&mut self.new_density).hint_text("e.g. 1.12").desired_width(120.0));
                    ui.end_row();
                    ui.label("Bulk density (g/cm³)");
                    ui.add(egui::TextEdit::singleline(&mut self.new_bulk).hint_text("optional").desired_width(120.0));
                    ui.end_row();
                });
                ui.label(muted("Density: solid density from the datasheet, gives the part mass. Bulk density: loose pellets in the silo; leave blank to use half the density."));
                if let Some(e) = &self.new_err {
                    ui.label(RichText::new(e).color(theme::ERR));
                }
                ui.add_space(6.0);
                if ui.add_enabled(!self.new_name.trim().is_empty() && !self.new_density.trim().is_empty(), egui::Button::new(RichText::new("Create material").strong())).clicked() {
                    create = true;
                }
            });
        if create {
            self.create_material();
        }
        if !open {
            self.new_open = false;
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        // Dropped files: a CAD model or a sheet.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        for p in dropped {
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
            match ext.as_str() {
                "step" | "stp" | "stl" => self.open_model(p),
                "xlsx" | "xls" | "ods" | "csv" => self.add_rows_from_sheet(&p),
                _ => self.status = Some((format!("Unsupported file: .{ext}"), true)),
            }
        }
        // ↑ / ↓ step through layers when no text field has focus.
        let typing = ctx.memory(|m| m.focused().is_some());
        if !typing && let Some(plan) = &self.plan {
            let n = plan.layers.len();
            let (up, down) = ctx.input(|i| (i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::ArrowDown)));
            if up && self.selected + 1 < n {
                self.selected += 1;
                self.follow_smallest = false;
            }
            if down && self.selected > 0 {
                self.selected -= 1;
                self.follow_smallest = false;
            }
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context) {
        let Some(path) = self.screenshot.clone() else { return };
        if self.shot_done.load(std::sync::atomic::Ordering::SeqCst) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        let ready = !self.loading && !self.planning();
        if ready {
            self.screenshot_frames += 1;
        }
        if self.screenshot_frames == 10 {
            let done = self.shot_done.clone();
            let ctx2 = ctx.clone();
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |img| {
                if let Err(e) = crate::shot::save_png(&path, &img) {
                    eprintln!("screenshot failed: {e}");
                }
                done.store(true, std::sync::atomic::Ordering::SeqCst);
                ctx2.request_repaint();
            })));
        }
        ctx.request_repaint();
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.poll_worker();
        self.handle_input(&ctx);

        egui::Panel::top("header")
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::symmetric(20, 10)).stroke(egui::Stroke::new(1.0, theme::BORDER)))
            .show(ui, |ui| self.header(ui));

        let left = egui::Panel::left("inputs")
            .resizable(true)
            .default_size(340.0)
            .size_range(280.0..=620.0)
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(18, 14)).stroke(egui::Stroke::new(1.0, theme::BORDER)))
            .show(ui, |ui| panel_scroll(ui, "inputs_scroll", |ui| self.inputs(ui)));
        if std::env::var_os("MANTIS_DEBUG_LAYOUT").is_some() {
            eprintln!("left panel width {:.2}", left.response.rect.width());
        }

        egui::Panel::right("results")
            .resizable(true)
            .default_size(350.0)
            .size_range(300.0..=620.0)
            .frame(egui::Frame::new().fill(theme::PANEL).inner_margin(egui::Margin::symmetric(16, 12)).stroke(egui::Stroke::new(1.0, theme::BORDER)))
            .show(ui, |ui| {
                // Material-in-silo card pinned to the bottom-right corner.
                egui::Panel::bottom("silo")
                    .resizable(false)
                    .show_separator_line(false)
                    .frame(egui::Frame::new().inner_margin(egui::Margin { left: 0, right: 0, top: 8, bottom: 0 }))
                    .show(ui, |ui| self.silo_card(ui));
                panel_scroll(ui, "results_scroll", |ui| self.results(ui));
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BG).inner_margin(egui::Margin::same(14)))
            .show(ui, |ui| {
                self.viewer_toolbar(ui);
                ui.add_space(4.0);
                // Reserve room for the warning strip under the viewer.
                let n_warn = self.plan.as_ref().map(|p| p.warnings.iter().filter(|w| matches!(w, PlanWarning::LayersWithTravel { .. } | PlanWarning::LayersWithThinFeatures { .. } | PlanWarning::LayersWithOpenLoops { .. })).count()).unwrap_or(0);
                // A warning wraps to two lines when the viewer is narrow.
                let per_line = if ui.available_width() < 980.0 { 62.0 } else { 42.0 };
                let strip_h = n_warn as f32 * per_line;
                let h = (ui.available_height() - strip_h).max(200.0);
                ui.allocate_ui(egui::vec2(ui.available_width(), h), |ui| {
                    viewer::show(ui, &mut self.cam, &self.view, self.display.as_ref(), self.plan.as_ref(), self.warp.as_ref(), self.selected);
                });
                ui.add_space(6.0);
                self.warnings_strip(ui);
            });

        self.calibration_window(&ctx);
        self.new_material_window(&ctx);
        self.refresh_warp();

        self.flush_material();
        if self.needs_save {
            self.needs_save = false;
            self.save_state();
        }
        self.handle_screenshot(&ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_material();
        self.save_state();
    }
}

/// Vertical scroll area that holds its contents to exactly the panel width,
/// with the scroll bar always shown, so the width never depends on content.
fn panel_scroll(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
        .show(ui, |ui| {
            let w = ui.available_width();
            ui.set_min_width(w);
            ui.set_max_width(w);
            add(ui)
        });
}

/// A result tile inside the joined pair.
fn tile(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new().fill(theme::PANEL2).inner_margin(egui::Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.0;
        add(ui)
    });
}

/// The app's mark, as in the icon: a nozzle dot over stacked red beads.
fn logo_mark(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
    let p = ui.painter();
    p.circle_filled(r.min + egui::vec2(11.0, 2.5), 2.2, theme::ACCENT_HI);
    let s = egui::Stroke::new(2.2, theme::ACCENT);
    for (y, half) in [(7.5, 3.5), (12.0, 5.5), (16.5, 7.5), (21.0, 9.5)] {
        p.line_segment([r.min + egui::vec2(11.0 - half, y), r.min + egui::vec2(11.0 + half, y)], s);
    }
}

fn seg_button(ui: &mut egui::Ui, text: &str, selected: bool) -> egui::Response {
    let (fill, fg, stroke) = if selected { (theme::CONTROL, theme::TEXT, theme::CONTROL) } else { (theme::PANEL2, theme::MUTED, theme::BORDER) };
    ui.add_sized([ui.available_width(), 36.0], egui::Button::new(RichText::new(text).color(fg)).fill(fill).stroke(egui::Stroke::new(1.0, stroke)))
}

fn legend(ui: &mut egui::Ui, color: Color32, dashed: bool, text: &str) {
    ui.label(RichText::new(text).size(12.5));
    let (r, _) = ui.allocate_exact_size(egui::vec2(24.0, 14.0), egui::Sense::hover());
    let (a, b) = (r.left_center(), r.right_center());
    if dashed {
        ui.painter().extend(egui::Shape::dashed_line(&[a, b], egui::Stroke::new(2.5, color), 5.0, 3.0));
    } else {
        ui.painter().line_segment([a, b], egui::Stroke::new(3.0, color));
    }
    ui.add_space(8.0);
}

fn fmt_num(v: f64) -> String {
    let s = format!("{v:.2}");
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// "Remove model" button: a quiet grey outline (red is the main colour in
/// this theme, so it is not used for removing).
fn remove_button(ui: &mut egui::Ui) -> egui::Response {
    ui.add(egui::Button::new(RichText::new("Remove model").size(13.5).color(Color32::from_rgb(0xC9, 0xC9, 0xCD))).fill(Color32::TRANSPARENT).stroke(egui::Stroke::new(1.0, theme::CONTROL)))
        .on_hover_text("Clear the imported part and its results")
}

fn parse_num(t: &str) -> Option<f64> {
    t.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite())
}

fn fmt_kg(kg: f64) -> String {
    if kg >= 100.0 { format!("{kg:.0}") } else { format!("{kg:.1}") }
}

/// Small silo picture (cone under a cylinder) filled to `frac` of its volume.
/// Shape only: no dimensions are shown.
fn silo_gauge(ui: &mut egui::Ui, frac: f32, fits: bool) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(52.0, 86.0), egui::Sense::hover());
    let p = ui.painter_at(rect.expand(2.0));
    let (l, r, t, b) = (rect.left() + 4.0, rect.right() - 4.0, rect.top() + 2.0, rect.bottom() - 2.0);
    let cx = rect.center().x;
    let cone_top = t + (b - t) * 0.62;
    let half_outlet = 3.5;
    // Width of the silo at height y (screen coords).
    let half_w = |y: f32| {
        if y <= cone_top { (r - l) / 2.0 } else { half_outlet + ((r - l) / 2.0 - half_outlet) * (b - y) / (b - cone_top) }
    };
    // Fill: find the level by volume (sum of thin slices).
    let n = 60;
    let dy = (b - t) / n as f32;
    let slice = |i: usize| {
        let y = b - (i as f32 + 0.5) * dy;
        half_w(y).powi(2)
    };
    let total: f32 = (0..n).map(slice).sum();
    let mut acc = 0.0;
    let mut level = b;
    for i in 0..n {
        if acc >= frac * total {
            break;
        }
        acc += slice(i);
        level = b - (i as f32 + 1.0) * dy;
    }
    let fill = if fits { theme::ACCENT.gamma_multiply(0.35) } else { theme::ERR.gamma_multiply(0.35) };
    // Filled region as a polygon from the outlet up to `level`.
    let mut pts = Vec::new();
    let steps = 24;
    for k in 0..=steps {
        let y = b - (b - level) * k as f32 / steps as f32;
        pts.push(egui::pos2(cx + half_w(y), y));
    }
    for k in (0..=steps).rev() {
        let y = b - (b - level) * k as f32 / steps as f32;
        pts.push(egui::pos2(cx - half_w(y), y));
    }
    if frac > 0.0 {
        p.add(egui::Shape::convex_polygon(pts, fill, egui::Stroke::NONE));
    }
    let outline = [
        egui::pos2(l, t),
        egui::pos2(l, cone_top),
        egui::pos2(cx - half_outlet, b),
        egui::pos2(cx + half_outlet, b),
        egui::pos2(r, cone_top),
        egui::pos2(r, t),
    ];
    p.add(egui::Shape::line(outline.to_vec(), egui::Stroke::new(1.5, theme::MUTED)));
    if frac > 0.0 && frac < 1.0 {
        p.line_segment([egui::pos2(cx - half_w(level), level), egui::pos2(cx + half_w(level), level)], egui::Stroke::new(1.5, if fits { theme::ACCENT } else { theme::ERR }));
    }
}

fn fmt_duration(s: f64) -> String {
    let m = (s / 60.0).round() as u64;
    if m >= 60 { format!("{} h {:02} min", m / 60, m % 60) } else { format!("{m} min") }
}
