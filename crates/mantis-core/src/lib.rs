//! Mantis core: print pre-check for large-format 3D printing.
//!
//! Pipeline: load STL/STEP -> slice into layers (layer height = bead height)
//! -> place the bead (solid: inside; surface: centred) -> join loops with
//! travel moves -> pick ONE print speed from the smallest layer so it hits
//! the target layer time -> volumetric flow -> extruder speed from the
//! calibration line. Printed volume × material density gives the mass,
//! and the silo model turns that into the material to load.

pub mod extruder;
pub mod materials;
pub mod mesh;
pub mod silo;
pub mod warp;
pub mod slicer;
pub mod speeds;
pub mod step;
pub mod toolpath;

pub use extruder::{ExtruderProfile, LinearFit, Suggestion};
pub use mesh::Mesh;
pub use silo::{material_need, MaterialNeed, Silo};
pub use warp::{warp_map, WarpLevel, WarpMap, WarpSettings};
pub use slicer::{slice_at, CrossSection};
pub use speeds::{plan_print, PrintPlan, PrintSettings};
pub use toolpath::{ModelType, MoveKind};

#[cfg(test)]
mod tests {
    use super::*;
    use mesh::primitives::{cuboid, frustum};
    use speeds::PlanWarning;
    use std::f64::consts::PI;
    use toolpath::{layer_path, PathWarning};

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }
    fn fixture(name: &str) -> String {
        format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
    }
    fn settings(model: ModelType, bead_w: f64, bead_h: f64) -> PrintSettings {
        PrintSettings { model_type: model, bead_width_mm: bead_w, bead_height_mm: bead_h, ..Default::default() }
    }

    // ---------- slicing ----------

    #[test]
    fn cube_cross_section_perimeter() {
        let cs = slice_at(&cuboid(1000.0, 500.0, 300.0), 150.0);
        assert_eq!(cs.contours.len(), 1);
        assert!(close(cs.perimeter_mm(), 3000.0, 1e-6));
        assert_eq!(cs.contours[0].points.len(), 4);
    }

    #[test]
    fn slicing_on_a_vertex_plane_is_stable() {
        let m = cuboid(100.0, 100.0, 100.0);
        assert!(slice_at(&m, 100.0).contours.is_empty());
        assert!(close(slice_at(&m, 0.0).perimeter_mm(), 400.0, 1e-6));
    }

    #[test]
    fn stl_round_trip() {
        let back = Mesh::from_stl_bytes(&cuboid(10.0, 20.0, 30.0).to_binary_stl()).unwrap();
        assert_eq!(back.triangles.len(), 12);
    }

    // ---------- bead placement ----------

    #[test]
    fn solid_bead_sits_inside_by_half_width() {
        // 1000 x 500 box, 40 mm bead -> centreline box is 960 x 460.
        let cs = slice_at(&cuboid(1000.0, 500.0, 100.0), 50.0);
        let lp = layer_path(&cs, ModelType::Solid, 40.0, 0, None);
        assert!(close(lp.print_length_mm, 2.0 * (960.0 + 460.0), 1e-6));
        assert_eq!(lp.travel_length_mm, 0.0);
    }

    #[test]
    fn surface_bead_is_centred_on_surface() {
        let cs = slice_at(&frustum(400.0, 400.0, 100.0, 256), 50.0);
        let lp = layer_path(&cs, ModelType::Surface, 40.0, 0, None);
        assert!(close(lp.print_length_mm, cs.perimeter_mm(), 1e-6));
    }

    #[test]
    fn feature_thinner_than_bead_is_dropped_and_flagged() {
        let cs = slice_at(&cuboid(30.0, 500.0, 100.0), 50.0);
        let lp = layer_path(&cs, ModelType::Solid, 40.0, 0, None);
        assert!(lp.is_empty());
        assert!(matches!(lp.warnings[0], PathWarning::FeatureThinnerThanBead { dropped_loops: 1 }));
    }

    #[test]
    fn hole_gets_one_travel_move_and_grows_outward() {
        let mut outer = frustum(300.0, 300.0, 100.0, 128);
        let inner = frustum(200.0, 200.0, 100.0, 128);
        outer.triangles.extend(inner.triangles.iter().map(|t| mesh::Triangle { v: [t.v[0], t.v[2], t.v[1]] }));
        let cs = slice_at(&outer, 50.0);
        assert_eq!(cs.hole_count(), 1);
        let lp = layer_path(&cs, ModelType::Solid, 20.0, 0, None);
        let prints: Vec<_> = lp.moves.iter().filter(|m| m.kind == MoveKind::Print).collect();
        assert_eq!(prints.len(), 2);
        assert!(lp.warnings.iter().any(|w| matches!(w, PathWarning::TravelMoves { count: 1, .. })));
        // Outer centreline r = 290, hole centreline r = 210.
        let expected = 2.0 * PI * (290.0 + 210.0);
        assert!(close(lp.print_length_mm, expected, expected * 2e-3));
    }

    // ---------- constant speed ----------

    #[test]
    fn speed_is_set_by_smallest_layer_and_shared() {
        // Taper 1000 -> 500 dia: top layer is the smallest.
        let m = frustum(500.0, 250.0, 300.0, 180);
        let s = settings(ModelType::Surface, 7.0, 3.0);
        let plan = plan_print(&m, &s);
        let r = plan.reference_layer.unwrap();
        assert_eq!(r, plan.layers.len() - 1);
        assert!(close(plan.layers[r].layer_time_s, 90.0, 1e-9));
        assert!(close(plan.min_layer_time_s, 90.0, 1e-9));
        // Bottom layer is ~2x the perimeter, so ~2x the time.
        assert!(plan.layers[0].layer_time_s > 170.0);
        assert!(close(plan.flow_mm3_s, plan.print_speed_mm_s * 21.0, 1e-9));
    }

    #[test]
    fn travel_runs_at_one_and_a_half_times_print_speed() {
        // Two separate 100 x 100 towers 300 mm apart: 1 travel move per layer.
        let mut a = cuboid(100.0, 100.0, 30.0);
        let mut b = cuboid(100.0, 100.0, 30.0);
        for t in &mut b.triangles {
            for p in &mut t.v {
                p.x += 300.0;
            }
        }
        a.triangles.append(&mut b.triangles);
        let s = settings(ModelType::Surface, 7.0, 3.0);
        let plan = plan_print(&a, &s);
        let l = &plan.layers[0];
        let (pr, tr) = (l.path.print_length_mm, l.path.travel_length_mm);
        assert!(close(pr, 800.0, 1e-6) && close(tr, 200.0, 1e-6));
        // Effective length 800 + 200/1.5 over 90 s.
        assert!(close(plan.print_speed_mm_s, (800.0 + 200.0 / 1.5) / 90.0, 1e-9));
        assert!(close(plan.travel_speed_mm_s, 1.5 * plan.print_speed_mm_s, 1e-9));
        assert!(close(l.layer_time_s, pr / plan.print_speed_mm_s + tr / plan.travel_speed_mm_s, 1e-9));
    }

    #[test]
    fn machine_limit_caps_speed() {
        let m = cuboid(20_000.0, 20_000.0, 6.0);
        let mut s = settings(ModelType::Surface, 7.0, 3.0);
        s.limits.max_speed_mm_s = 200.0;
        let plan = plan_print(&m, &s);
        assert_eq!(plan.print_speed_mm_s, 200.0);
        assert!(plan.warnings.iter().any(|w| matches!(w, PlanWarning::SpeedCappedAtMax { .. })));
    }

    // ---------- extruder (user's sheet) ----------

    #[test]
    fn users_sheet_imports_and_fits() {
        let mut p = ExtruderProfile::new("ASA 7mm", "RPM");
        let notes = p.import_csv(&std::fs::read_to_string(fixture("extruder_sheet.csv")).unwrap()).unwrap();
        assert_eq!(p.points.len(), 22);
        assert!(notes.is_empty(), "flow column should equal speed x width x height: {notes:?}");
        let f = p.fit().unwrap();
        assert!(f.r_squared > 0.999, "r2 = {}", f.r_squared);
        // Sheet rows: 315 mm³/s -> 8, 2520 -> 65.27
        assert!(close(f.predict(315.0), 8.0, 0.3));
        assert!(close(f.predict(2520.0), 65.27, 0.5));
        assert!(p.suggest(3000.0).unwrap().extrapolated);
    }

    #[test]
    fn users_sheet_from_xlsx_matches_csv() {
        let mut a = ExtruderProfile::new("csv", "RPM");
        a.import_csv(&std::fs::read_to_string(fixture("extruder_sheet.csv")).unwrap()).unwrap();
        let mut b = ExtruderProfile::new("xlsx", "RPM");
        b.import_spreadsheet(fixture("extruder_sheet.xlsx")).unwrap();
        assert_eq!(a.points.len(), b.points.len());
        assert!(close(a.fit().unwrap().slope, b.fit().unwrap().slope, 1e-9));
    }

    #[test]
    fn field_result_pulls_the_line() {
        let mut p = ExtruderProfile::new("t", "RPM");
        p.import_csv(&std::fs::read_to_string(fixture("extruder_sheet.csv")).unwrap()).unwrap();
        let before = p.suggest(630.0).unwrap().extruder_speed; // 30 mm/s, 7x3
        p.add_field_result(30.0, 7.0, 3.0, 15.0, "16.2 over-extruded");
        let after = p.suggest(630.0).unwrap().extruder_speed;
        assert!(after < before && after > 15.0);
    }

    // ---------- material library ----------

    fn temp_lib(tag: &str) -> materials::MaterialLibrary {
        let dir = std::env::temp_dir().join(format!("mantis-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        materials::MaterialLibrary::open(dir).unwrap()
    }

    #[test]
    fn builtin_ppgf_is_written_and_matches_sheet() {
        let lib = temp_lib("builtin");
        assert_eq!(lib.list(), vec!["PPGF".to_string()]);
        let m = lib.load("PPGF").unwrap();
        assert_eq!(m.profile.count(extruder::PointSource::Sheet), 22);
        let mut sheet = ExtruderProfile::new("s", "");
        sheet.import_csv(&std::fs::read_to_string(fixture("extruder_sheet.csv")).unwrap()).unwrap();
        assert!(close(m.profile.fit().unwrap().slope, sheet.fit().unwrap().slope, 1e-12));
    }

    #[test]
    fn new_material_starts_from_ppgf_then_learns() {
        let lib = temp_lib("learn");
        let mut m = lib.create("ASA-CF", "PPGF", 1.15, None).unwrap();
        assert_eq!(m.based_on.as_deref(), Some("PPGF"));
        assert_eq!(m.profile.count(extruder::PointSource::Inherited), 22);
        let ppgf = lib.load("PPGF").unwrap().profile.suggest(630.0).unwrap().extruder_speed;
        assert!(close(m.profile.suggest(630.0).unwrap().extruder_speed, ppgf, 1e-9));

        // Material runs about 20 % richer than PPGF. Two results: still blended.
        m.profile.add_field_result(20.0, 7.0, 3.0, 13.0, "");
        m.profile.add_field_result(30.0, 7.0, 3.0, 19.5, "bead, ok");
        assert!(m.profile.uses_inherited());
        let blended = m.profile.suggest(630.0).unwrap().extruder_speed;
        assert!(blended > ppgf && blended < 19.5);
        // Third distinct flow: inherited rows drop out, line is the material's own.
        m.profile.add_field_result(45.0, 7.0, 3.0, 29.3, "");
        assert!(!m.profile.uses_inherited());
        let own = m.profile.suggest(630.0).unwrap().extruder_speed;
        assert!(close(own, 19.5, 0.3), "{own}");

        // Saved to disk and read back identically (note with a comma survives).
        lib.save(&m).unwrap();
        let back = lib.load("ASA-CF").unwrap();
        assert_eq!(back.profile.points.len(), 25);
        assert_eq!(back.profile.points[23].note, "bead, ok");
        assert!(close(back.profile.suggest(630.0).unwrap().extruder_speed, own, 1e-9));
        assert_eq!(lib.list(), vec!["PPGF".to_string(), "ASA-CF".to_string()]);
    }

    #[test]
    fn material_names_are_checked_and_ppgf_is_protected() {
        let lib = temp_lib("names");
        assert!(lib.create("PPGF", "PPGF", 1.1, None).is_err());
        assert!(lib.create("ppgf", "PPGF", 1.1, None).is_err());
        assert!(lib.create("a/b", "PPGF", 1.1, None).is_err());
        assert!(lib.create("CON", "PPGF", 1.1, None).is_err());
        assert!(lib.create("", "PPGF", 1.1, None).is_err());
        assert!(lib.delete("PPGF").is_err());
        lib.create("PETG 30% GF", "PPGF", 1.3, None).unwrap();
        lib.delete("PETG 30% GF").unwrap();
        assert_eq!(lib.list(), vec!["PPGF".to_string()]);
        assert!(lib.dir.join("deleted").join("PETG 30% GF.csv").exists());
    }

    // ---------- STEP ----------

    #[test]
    fn step_solid_with_hole() {
        let mut m = Mesh::load(fixture("solid_column_hole.step")).unwrap();
        m.drop_to_bed();
        let b = m.bounds().size();
        assert!(close(b.x, 1000.0, 1.0) && close(b.z, 400.0, 1e-6));
        let cs = slice_at(&m, 200.0);
        assert_eq!((cs.outer_count(), cs.hole_count()), (1, 1));
        // Outer circle r = 375 at mid-height, plus 200 x 200 square hole.
        let expected = 2.0 * PI * 375.0 + 800.0;
        assert!(close(cs.perimeter_mm(), expected, 2.0), "{}", cs.perimeter_mm());
        let plan = plan_print(&m, &settings(ModelType::Solid, 7.0, 3.0));
        assert!(plan.warnings.iter().any(|w| matches!(w, PlanWarning::LayersWithTravel { .. })));
    }

    #[test]
    fn step_two_towers_need_travel_above_plate() {
        let m = Mesh::load(fixture("solid_two_towers.step")).unwrap();
        assert_eq!(slice_at(&m, 30.0).contours.len(), 1);
        let cs = slice_at(&m, 200.0);
        assert_eq!(cs.outer_count(), 2);
        let plan = plan_print(&m, &settings(ModelType::Solid, 7.0, 3.0));
        // The smallest layer is a tower layer (2 towers + 1 travel).
        let r = plan.reference_layer.unwrap();
        assert!(plan.layers[r].z_mm > 60.0);
    }

    #[test]
    fn step_surface_skin_is_one_closed_loop() {
        let m = Mesh::load(fixture("surface_skin.step")).unwrap();
        let cs = slice_at(&m, 250.0);
        assert!(cs.is_single_continuous_loop());
        // Cone skin r 400 -> 250 over 500: r = 325 at mid-height.
        assert!(close(cs.perimeter_mm(), 2.0 * PI * 325.0, 2.0), "{}", cs.perimeter_mm());
    }

    #[test]
    fn step_open_surface_alternates_direction() {
        let m = Mesh::load(fixture("surface_curved_wall.step")).unwrap();
        let s = settings(ModelType::Surface, 7.0, 3.0);
        let plan = plan_print(&m, &s);
        let a = &plan.layers[0].path.moves[0].points;
        let b = &plan.layers[1].path.moves[0].points;
        assert!(!slice_at(&m, 1.5).contours[0].closed);
        // Layer 2 starts where layer 1 ended (no travel back).
        let (ea, sb) = (a.last().unwrap(), b.first().unwrap());
        assert!(((ea.x - sb.x).powi(2) + (ea.y - sb.y).powi(2)).sqrt() < 1.0);
    }

    // ---------- density and silo ----------

    #[test]
    fn density_is_saved_with_the_material() {
        let lib = temp_lib("density");
        // PPGF gets the built-in density, also from an old v1 sheet without it.
        assert_eq!(lib.load("PPGF").unwrap().density(), Some(materials::BUILTIN_DENSITY));
        let v1 = materials::BUILTIN_CSV_V1;
        std::fs::write(lib.path_of("PPGF"), v1).unwrap();
        let old = lib.load("PPGF").unwrap();
        assert_eq!(old.density(), Some(materials::BUILTIN_DENSITY));
        assert!(old.bulk_is_estimated());
        assert!(close(old.bulk_density().unwrap(), 0.56, 1e-12));

        let m = lib.create("ABS-CF", "PPGF", 1.18, Some(0.62)).unwrap();
        let back = lib.load("ABS-CF").unwrap();
        assert_eq!((back.density(), back.bulk_density()), (Some(1.18), Some(0.62)));
        assert_eq!(back.profile.points.len(), m.profile.points.len());
        // Bad densities are refused.
        assert!(lib.create("X1", "PPGF", 0.0, None).is_err());
        assert!(lib.create("X2", "PPGF", 1.1, Some(1.5)).is_err());
    }

    #[test]
    fn silo_volume_cone_plus_cylinder() {
        let s = Silo { cylinder_diameter_mm: 600.0, cylinder_height_mm: 800.0, cone_height_mm: 400.0, outlet_diameter_mm: 0.0, ..Default::default() };
        let cone = PI * 300.0 * 300.0 * 400.0 / 3.0;
        let cyl = PI * 300.0 * 300.0 * 800.0;
        assert!(close(s.cone_volume_mm3(), cone, 1e-3));
        assert!(close(s.capacity_mm3(), cone + cyl, 1e-3));
        // Half-height of a sharp cone holds 1/8 of the cone.
        assert!(close(s.volume_below_mm3(200.0), cone / 8.0, 1e-3));
        // Height from volume is the inverse, in the cone and in the cylinder.
        for h in [37.0, 200.0, 399.0, 400.0, 650.0, 1199.0] {
            assert!(close(s.height_for_volume_mm(s.volume_below_mm3(h)), h, 1e-6), "{h}");
        }
        assert_eq!(s.height_for_volume_mm(1e15), 1200.0);
    }

    #[test]
    fn material_need_from_plan() {
        // 1000 x 500 x 300 box, solid, 7 x 3 bead: 100 layers of 2 x (993 + 493) mm.
        let m = cuboid(1000.0, 500.0, 300.0);
        let plan = plan_print(&m, &settings(ModelType::Solid, 7.0, 3.0));
        let path_mm = 100.0 * 2.0 * (993.0 + 493.0);
        assert!(close(plan.printed_volume_mm3(), path_mm * 21.0, 1e-3));

        let silo = Silo::default();
        let n = material_need(plan.printed_volume_mm3(), 1.12, 0.56, &silo);
        let printed = path_mm * 21.0 / 1000.0 * 1.12 / 1000.0; // kg
        assert!(close(n.printed_mass_kg, printed, 1e-9));
        let used = printed * 1.10 + silo.purge_kg;
        let reserve = silo.volume_below_mm3(silo.reserve_height_mm) * 0.56 / 1e6;
        assert!(close(n.load_mass_kg, used + reserve, 1e-9));
        assert!(n.fits && n.top_up_kg == 0.0);
        // Fill height holds exactly the load.
        assert!(close(silo.volume_below_mm3(n.fill_height_mm) * 0.56 / 1e6, n.load_mass_kg, 1e-6));
        assert!(n.fill_fraction > 0.0 && n.fill_fraction < 1.0);

        // A tiny silo cannot hold it: flagged with the top-up amount.
        let small = Silo { cylinder_diameter_mm: 200.0, cylinder_height_mm: 200.0, cone_height_mm: 100.0, outlet_diameter_mm: 40.0, reserve_height_mm: 10.0, ..Default::default() };
        let t = material_need(plan.printed_volume_mm3(), 1.12, 0.56, &small);
        assert!(!t.fits && close(t.top_up_kg, t.load_mass_kg - t.capacity_kg, 1e-9));
        assert_eq!(t.fill_fraction, 1.0);
    }

    #[test]
    fn silo_file_is_created_and_read() {
        let dir = std::env::temp_dir().join(format!("mantis-silo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("silo.json");
        let (s, err) = Silo::load_or_create(&path);
        assert!(err.is_none() && s == Silo::default() && path.exists());
        // Edit one value; missing keys keep their defaults.
        std::fs::write(&path, r#"{ "cylinder_diameter_mm": 900, "cone_height_mm": 500 }"#).unwrap();
        let (s, err) = Silo::load_or_create(&path);
        assert!(err.is_none());
        assert_eq!((s.cylinder_diameter_mm, s.cone_height_mm, s.cylinder_height_mm), (900.0, 500.0, Silo::default().cylinder_height_mm));
        // A broken file falls back to the defaults and says why.
        std::fs::write(&path, "{ not json").unwrap();
        let (s, err) = Silo::load_or_create(&path);
        assert!(err.is_some() && s == Silo::default());
    }

    // ---------- manual speed ----------

    #[test]
    fn manual_speed_recomputes_times_and_flow() {
        let m = cuboid(1000.0, 500.0, 300.0);
        let s = settings(ModelType::Solid, 7.0, 3.0);
        let auto = plan_print(&m, &s);
        let v = auto.print_speed_mm_s * 0.5;
        let man = auto.with_manual_speed(v);
        assert!(man.is_manual() && !auto.is_manual());
        assert!(close(man.print_speed_mm_s, v, 1e-12));
        assert!(close(man.flow_mm3_s, v * 21.0, 1e-9));
        assert!(close(man.travel_speed_mm_s, v * 1.5, 1e-9));
        // Half the speed: every layer and the total take twice as long.
        assert!(close(man.total_time_s, auto.total_time_s * 2.0, 1e-6));
        assert!(close(man.min_layer_time_s, auto.min_layer_time_s * 2.0, 1e-6));
        // Paths and material do not change.
        assert!(close(man.printed_volume_mm3(), auto.printed_volume_mm3(), 1e-9));
        assert!(matches!(man.warnings[0], PlanWarning::ManualSpeed { auto_mm_s } if close(auto_mm_s, auto.print_speed_mm_s, 1e-12)));
        // Faster than auto: smallest layer under target time; and limits.
        let fast = auto.with_manual_speed(400.0);
        assert!(fast.warnings.iter().any(|w| matches!(w, PlanWarning::LayerFasterThanTarget { .. })));
        assert!(fast.warnings.iter().any(|w| matches!(w, PlanWarning::ManualSpeedOutsideLimits { .. })));
        // Re-applying keeps the original automatic speed.
        let again = fast.with_manual_speed(v);
        assert!(matches!(again.warnings[0], PlanWarning::ManualSpeed { auto_mm_s } if close(auto_mm_s, auto.print_speed_mm_s, 1e-12)));
        assert!(!again.warnings.iter().any(|w| matches!(w, PlanWarning::LayerFasterThanTarget { .. })));
    }

    // ---------- warp risk ----------

    fn warp_of(m: &Mesh, ws: &WarpSettings) -> WarpMap {
        let plan = plan_print(m, &settings(ModelType::Solid, 7.0, 3.0));
        warp_map(&plan, ws, 1.0).unwrap()
    }

    #[test]
    fn warp_rectangle_corners_lift_first() {
        let w = warp_of(&cuboid(1200.0, 400.0, 60.0), &WarpSettings::default());
        let near_corner = |p: slicer::P2| {
            let (dx, dy) = (p.x.min(1200.0 - p.x), p.y.min(400.0 - p.y));
            dx < 30.0 && dy < 30.0
        };
        // The four riskiest points are at the four corners.
        let mut pts = w.points.clone();
        pts.sort_by(|a, b| b.risk.partial_cmp(&a.risk).unwrap());
        let top4: Vec<_> = pts.iter().take(40).filter(|p| near_corner(p.p)).collect();
        assert!(!top4.is_empty());
        for q in pts.iter().take(4) {
            assert!(near_corner(q.p), "{q:?}");
        }
        // Mid long edge is much safer than a corner.
        let mid = w.points.iter().filter(|p| (p.p.x - 600.0).abs() < 20.0).map(|p| p.risk).fold(0.0, f64::max);
        assert!(mid < 0.5 * w.max_risk, "mid {mid} max {}", w.max_risk);
        assert_eq!(w.level, WarpLevel::High);
        // A tab at every corner, and no outline stretch over the max spacing.
        assert!(w.tabs.iter().filter(|t| near_corner(t.p)).count() == 4);
        assert_tab_spacing(&w, 3200.0, 400.0);
        // Base layers are coloured up to the base height.
        assert_eq!(w.layers.len(), 10);
    }

    fn assert_tab_spacing(w: &WarpMap, perimeter: f64, max: f64) {
        assert!(w.tabs.len() as f64 >= (perimeter / max).ceil(), "{} tabs", w.tabs.len());
        for t in &w.tabs {
            let gap = w.tabs.iter().filter(|u| *u != t).map(|u| ((u.p.x - t.p.x).powi(2) + (u.p.y - t.p.y).powi(2)).sqrt()).fold(f64::MAX, f64::min);
            assert!(gap <= max + 1.0, "tab {:?} nearest {gap}", t.p);
        }
    }

    #[test]
    fn warp_round_part_is_even_and_small_parts_are_safer() {
        let big = warp_of(&frustum(500.0, 500.0, 30.0, 96), &WarpSettings::default());
        let (lo, hi) = big.points.iter().fold((f64::MAX, 0.0f64), |(a, b), p| (a.min(p.risk), b.max(p.risk)));
        assert!(hi - lo < 0.06, "{lo}..{hi}");
        assert_tab_spacing(&big, 2.0 * PI * 496.5, 400.0);
        assert_eq!(big.tabs.len(), 8);
        let small = warp_of(&cuboid(150.0, 100.0, 30.0), &WarpSettings::default());
        assert_eq!(small.level, WarpLevel::Low);
        assert!(small.max_risk < big.max_risk);
    }

    #[test]
    fn warp_islands_shrink_about_their_own_centre() {
        // Two separate 400 x 400 blocks, 400 mm apart.
        let mut m = cuboid(400.0, 400.0, 30.0);
        let mut b = cuboid(400.0, 400.0, 30.0);
        for t in &mut b.triangles {
            for v in &mut t.v {
                v.x += 800.0;
            }
        }
        m.triangles.extend(b.triangles);
        let w = warp_of(&m, &WarpSettings::default());
        // The inner corners (x = 400 and x = 800) are as risky as the outer ones.
        let corner = |x: f64| w.points.iter().filter(|p| (p.p.x - x).abs() < 15.0 && (p.p.y.min(400.0 - p.p.y)) < 15.0).map(|p| p.risk).fold(0.0, f64::max);
        assert!(close(corner(400.0), corner(0.0), 0.02), "{} {}", corner(400.0), corner(0.0));
        assert!(close(corner(800.0), corner(1200.0), 0.02));
    }

    #[test]
    fn warp_factor_is_saved_and_learns() {
        let lib = temp_lib("warp");
        let mut m = lib.load("PPGF").unwrap();
        assert_eq!(m.warp_factor, 1.0);
        m.record_base_result(materials::BaseResult::BadLift);
        m.record_base_result(materials::BaseResult::SomeLift);
        assert!(close(m.warp_factor, 1.25 * 1.10, 1e-12));
        lib.save(&m).unwrap();
        assert!(close(lib.load("PPGF").unwrap().warp_factor, 1.375, 1e-3));
        for _ in 0..50 {
            m.record_base_result(materials::BaseResult::NoLift);
        }
        assert_eq!(m.warp_factor, 0.5);
        // Higher factor = higher risk.
        let plan = plan_print(&cuboid(800.0, 300.0, 30.0), &settings(ModelType::Solid, 7.0, 3.0));
        let a = warp_map(&plan, &WarpSettings::default(), 1.0).unwrap();
        let b = warp_map(&plan, &WarpSettings::default(), 1.3).unwrap();
        assert!(b.max_risk > a.max_risk);
    }

    #[test]
    fn what_worked_at_your_own_print_speed() {
        // Operator ran 30 mm/s (not the planned speed) with extruder 18.
        let base = temp_lib("worked").load("PPGF").unwrap().profile;
        let mut prof = base.clone();
        let n = prof.points.len();
        prof.add_field_result(30.0, 7.0, 3.0, 18.0, "ran faster");
        let p = &prof.points[n];
        assert_eq!((p.print_speed_mm_s, p.extruder_speed), (30.0, 18.0));
        assert!(close(p.flow_mm3_s, 630.0, 1e-9));
        assert_eq!(p.source, extruder::PointSource::Field);
        // The fitted line moves toward the new point at that flow.
        let before = base.suggest(630.0).unwrap().extruder_speed;
        let after = prof.suggest(630.0).unwrap().extruder_speed;
        assert!((after - 18.0).abs() < (before - 18.0).abs());
    }
}
