//! Command-line front end for testing the backend before the GUI exists.
//!
//!   mantis <part.step|part.stl> [--surface] [--bead-width 7]
//!          [--bead-height 3] [--layer-time 90] [--min-speed 5] [--max-speed 250]
//!          [--scale 1] [--sheet sheet.csv|sheet.xlsx] [--density 1.12]
//!          [--bulk-density 0.56] [--silo silo.json] [--speed mm/s] [--json]

use mantis_core::speeds::PlanWarning;
use mantis_core::{material_need, plan_print, warp_map, ExtruderProfile, Mesh, ModelType, PrintSettings, Silo, WarpSettings};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        eprintln!("usage: mantis <part.step|stl> [--surface] [--bead-width mm] [--bead-height mm] [--layer-time s] [--min-speed mm/s] [--max-speed mm/s] [--scale k] [--sheet file] [--density g/cm3] [--bulk-density g/cm3] [--silo silo.json] [--speed mm/s] [--json]");
        return ExitCode::from(2);
    }
    let mut s = PrintSettings::default();
    let (mut scale, mut sheet, mut json) = (1.0, None::<String>, false);
    let (mut density, mut bulk, mut silo_file) = (mantis_core::materials::BUILTIN_DENSITY, None::<f64>, None::<String>);
    let mut manual_speed = None::<f64>;
    let mut i = 1;
    while i < args.len() {
        let num = |i: usize| args.get(i + 1).and_then(|v| v.parse::<f64>().ok()).unwrap_or_else(|| panic!("{} needs a number", args[i]));
        match args[i].as_str() {
            "--surface" => { s.model_type = ModelType::Surface; i -= 1; }
            "--solid" => { s.model_type = ModelType::Solid; i -= 1; }
            "--json" => { json = true; i -= 1; }
            "--bead-width" => s.bead_width_mm = num(i),
            "--bead-height" => s.bead_height_mm = num(i),
            "--layer-time" => s.target_layer_time_s = num(i),
            "--min-speed" => s.limits.min_speed_mm_s = num(i),
            "--max-speed" => s.limits.max_speed_mm_s = num(i),
            "--scale" => scale = num(i),
            "--sheet" => sheet = args.get(i + 1).cloned(),
            "--density" => density = num(i),
            "--bulk-density" => bulk = Some(num(i)),
            "--silo" => silo_file = args.get(i + 1).cloned(),
            "--speed" => manual_speed = Some(num(i)),
            other => { eprintln!("unknown option {other}"); return ExitCode::from(2); }
        }
        i += 2;
    }

    let mut mesh = match Mesh::load(&args[0]) {
        Ok(m) => m,
        Err(e) => { eprintln!("{e}"); return ExitCode::FAILURE; }
    };
    if scale != 1.0 { mesh.scale(scale); }
    mesh.drop_to_bed();
    let mut plan = plan_print(&mesh, &s);
    if let Some(v) = manual_speed {
        plan = plan.with_manual_speed(v);
    }

    let profile = sheet.map(|p| {
        let mut prof = ExtruderProfile::new("sheet", "");
        let r = if p.to_lowercase().ends_with(".csv") {
            prof.import_csv(&std::fs::read_to_string(&p).expect("could not read sheet"))
        } else {
            prof.import_spreadsheet(&p)
        };
        r.expect("could not import sheet");
        prof
    });

    if json {
        println!("{}", serde_json::to_string_pretty(&plan).unwrap());
        return ExitCode::SUCCESS;
    }

    let b = mesh.bounds().size();
    println!("Part      {:.0} x {:.0} x {:.0} mm, {} triangles, {:?} model", b.x, b.y, b.z, mesh.triangles.len(), s.model_type);
    println!("Bead      {} mm wide x {} mm high, {} layers", s.bead_width_mm, s.bead_height_mm, plan.layers.len());
    let Some(r) = plan.reference_layer else { println!("Nothing to print."); return ExitCode::FAILURE; };
    let rl = &plan.layers[r];
    println!("Smallest  layer {} at z {:.1} mm: {:.0} mm path ({:.0} print + {:.0} travel)", r + 1, rl.z_mm, rl.path.total_length_mm(), rl.path.print_length_mm, rl.path.travel_length_mm);
    println!();
    println!("PRINT SPEED      {:.2} mm/s  (all layers)", plan.print_speed_mm_s);
    println!("TRAVEL SPEED     {:.2} mm/s", plan.travel_speed_mm_s);
    println!("VOLUMETRIC FLOW  {:.0} mm³/s", plan.flow_mm3_s);
    if let Some(p) = &profile {
        match p.suggest(plan.flow_mm3_s) {
            Ok(sg) => {
                let f = p.fit().unwrap();
                println!("EXTRUDER SPEED   {:.2}  (± {:.2}){}", sg.extruder_speed, sg.uncertainty, if sg.extrapolated { "  outside sheet range" } else { "" });
                println!("                 line: extruder = {:.5} x flow + {:.3}, R² {:.4}, {} points", f.slope, f.intercept, f.r_squared, f.n_points);
            }
            Err(e) => println!("EXTRUDER SPEED   - ({e})"),
        }
    }
    println!("LAYER TIME       {:.1} to {:.1} min, total {:.0} min", plan.min_layer_time_s / 60.0, plan.max_layer_time_s / 60.0, plan.total_time_s / 60.0);
    println!("PATH             {:.1} m print, {:.1} m travel", plan.total_print_path_m, plan.total_travel_path_m);
    let silo = match &silo_file {
        Some(f) => {
            let (s, err) = Silo::load_or_create(std::path::Path::new(f));
            if let Some(e) = err { eprintln!("{e}"); }
            s
        }
        None => Silo::default(),
    };
    let bulk = bulk.unwrap_or(density * mantis_core::materials::DEFAULT_BULK_FACTOR);
    let need = material_need(plan.printed_volume_mm3(), density, bulk, &silo);
    println!("MATERIAL         part {:.1} kg ({:.1} L at {density} g/cm³)", need.printed_mass_kg, need.printed_volume_cm3 / 1000.0);
    println!("LOAD IN SILO     {:.1} kg  (fill to {:.0} % of silo, holds {:.0} kg)", need.load_mass_kg, need.fill_fraction * 100.0, need.capacity_kg);
    if !need.fits {
        println!("WARNING  more than the silo holds; top up {:.1} kg during the print", need.top_up_kg);
    }
    if let Some(w) = warp_map(&plan, &WarpSettings::default(), 1.0) {
        println!("WARP RISK        {:?} (max {:.2}), {} hold-down tabs suggested", w.level, w.max_risk, w.tabs.len());
        for t in &w.tabs {
            println!("                 tab at x {:.0}, y {:.0}  risk {:.2}", t.p.x, t.p.y, t.risk);
        }
    }
    for w in &plan.warnings {
        let fmt_layers = |l: &Vec<usize>| {
            let first: Vec<String> = l.iter().take(6).map(|x| (x + 1).to_string()).collect();
            format!("{}{}", first.join(", "), if l.len() > 6 { format!(" … ({} layers)", l.len()) } else { String::new() })
        };
        match w {
            PlanWarning::SpeedCappedAtMax { wanted_mm_s } => println!("WARNING  needs {wanted_mm_s:.1} mm/s, above machine max; speed capped"),
            PlanWarning::SpeedRaisedToMin { wanted_mm_s } => println!("WARNING  needs {wanted_mm_s:.1} mm/s, below machine min; speed raised"),
            PlanWarning::LayersWithTravel { layers } => println!("NOTE     travel (non-print) moves on layers {}", fmt_layers(layers)),
            PlanWarning::LayersWithThinFeatures { layers } => println!("WARNING  feature thinner than bead on layers {}", fmt_layers(layers)),
            PlanWarning::LayersWithOpenLoops { layers } => println!("WARNING  model not watertight on layers {} (try Surface mode?)", fmt_layers(layers)),
            PlanWarning::NothingToPrint => println!("WARNING  nothing to print"),
            PlanWarning::ManualSpeed { auto_mm_s } => println!("NOTE     manual print speed (automatic would be {auto_mm_s:.2} mm/s)"),
            PlanWarning::ManualSpeedOutsideLimits { min_mm_s, max_mm_s } => println!("WARNING  manual speed outside machine limits {min_mm_s}-{max_mm_s} mm/s"),
            PlanWarning::LayerFasterThanTarget { layer, layer_time_s } => println!("WARNING  smallest layer ({}) takes {:.2} min, under the target layer time", layer + 1, layer_time_s / 60.0),
        }
    }
    ExitCode::SUCCESS
}
