//! Mantis core: print pre-check for large-format 3D printing.
//!
//! Pipeline: load STL/STEP -> slice into layers (layer height = bead height)
//! -> place the bead (solid: inside; surface: centred) -> join loops with
//! travel moves -> pick ONE print speed from the smallest layer so it hits
//! the target layer time -> volumetric flow -> extruder speed from the
//! calibration line.

pub mod extruder;
pub mod materials;
pub mod mesh;
pub mod slicer;
pub mod speeds;
pub mod step;
pub mod toolpath;

pub use extruder::{ExtruderProfile, LinearFit, Suggestion};
pub use mesh::Mesh;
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
        let mut m = lib.create("ASA-CF", "PPGF").unwrap();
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
        assert!(lib.create("PPGF", "PPGF").is_err());
        assert!(lib.create("ppgf", "PPGF").is_err());
        assert!(lib.create("a/b", "PPGF").is_err());
        assert!(lib.create("CON", "PPGF").is_err());
        assert!(lib.create("", "PPGF").is_err());
        assert!(lib.delete("PPGF").is_err());
        lib.create("PETG 30% GF", "PPGF").unwrap();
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
}
