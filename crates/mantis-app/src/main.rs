//! Mantis Pre-Check desktop app.
//!
//!   mantis-precheck [model.step|stl] [--material NAME] [--surface]
//!                   [--demo] [--layer N] [--speed mm/s] [--calibration]
//!                   [--screenshot out.png]

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod persist;
mod shot;
mod theme;
mod viewer;
mod worker;

use app::{App, StartOptions};
use eframe::egui;

fn main() -> eframe::Result<()> {
    let mut opts = StartOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--material" => opts.material = args.next(),
            "--screenshot" => opts.screenshot = args.next().map(Into::into),
            "--layer" => opts.layer = args.next().and_then(|v| v.parse().ok()),
            "--speed" => opts.speed = args.next().and_then(|v| v.parse().ok()),
            "--view" => {
                // --view yaw,pitch,zoom (radians, radians, factor)
                let v: Vec<f32> = args.next().unwrap_or_default().split(',').filter_map(|x| x.trim().parse().ok()).collect();
                if v.len() == 3 {
                    opts.view = Some((v[0], v[1], v[2]));
                }
            }
            "--calibration" => opts.show_calibration = true,
            "--surface" => opts.surface = true,
            "--demo" => opts.demo = true,
            "--new-material" => opts.new_material = true,
            other if !other.starts_with("--") => opts.model = Some(other.into()),
            other => eprintln!("ignoring unknown option {other}"),
        }
    }

    let native = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Mantis Pre-Check")
            .with_app_id("mantis-precheck")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1100.0, 680.0])
            .with_drag_and_drop(true)
            .with_icon(window_icon()),
        ..Default::default()
    };
    eframe::run_native("Mantis Pre-Check", native, Box::new(move |cc| Ok(Box::new(App::new(cc, opts)))))
}

/// Window/taskbar icon, decoded from the embedded PNG.
fn window_icon() -> egui::IconData {
    let bytes: &[u8] = include_bytes!("../../../assets/icon.png");
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let Ok(mut reader) = decoder.read_info() else { return egui::IconData::default() };
    let mut buf = vec![0; reader.output_buffer_size().unwrap_or(0)];
    let Ok(info) = reader.next_frame(&mut buf) else { return egui::IconData::default() };
    if info.color_type != png::ColorType::Rgba {
        return egui::IconData::default();
    }
    buf.truncate(info.buffer_size());
    egui::IconData { rgba: buf, width: info.width, height: info.height }
}
