//! 3D viewer: orthographic camera, drawn with egui's painter.
//!
//! * Left-drag: orbit. Right- or middle-drag: pan. Scroll: zoom.
//! * The model is drawn as a translucent shaded mesh (depth-sorted).
//! * Every few layers are drawn as thin grey toolpaths; the selected layer
//!   is drawn thick in the accent colour, with travel moves dashed.

use crate::theme;
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Sense, Shape, Stroke};
use mantis_core::mesh::{Mesh, Vec3};
use mantis_core::speeds::PrintPlan;
use mantis_core::MoveKind;

/// Pre-computed triangle data for fast redraws.
pub struct DisplayMesh {
    tris: Vec<[Vec3; 3]>,
    normals: Vec<Vec3>,
    pub min: Vec3,
    pub max: Vec3,
}

const MAX_DISPLAY_TRIS: usize = 80_000;

impl DisplayMesh {
    pub fn new(mesh: &Mesh) -> Self {
        let b = mesh.bounds();
        let step = mesh.triangles.len().div_ceil(MAX_DISPLAY_TRIS).max(1);
        let mut tris = Vec::new();
        let mut normals = Vec::new();
        for t in mesh.triangles.iter().step_by(step) {
            let [a, b, c] = t.v;
            let (u, w) = (sub(b, a), sub(c, a));
            let n = cross(u, w);
            let l = (n.x * n.x + n.y * n.y + n.z * n.z).sqrt();
            if l < 1e-12 {
                continue;
            }
            tris.push(t.v);
            normals.push(Vec3::new(n.x / l, n.y / l, n.z / l));
        }
        Self { tris, normals, min: b.min, max: b.max }
    }
    fn centre(&self) -> Vec3 {
        Vec3::new((self.min.x + self.max.x) / 2.0, (self.min.y + self.max.y) / 2.0, (self.min.z + self.max.z) / 2.0)
    }
    fn diagonal(&self) -> f64 {
        let d = sub(self.max, self.min);
        (d.x * d.x + d.y * d.y + d.z * d.z).sqrt().max(1.0)
    }
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x - b.x, a.y - b.y, a.z - b.z)
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.y * b.z - a.z * b.y, a.z * b.x - a.x * b.z, a.x * b.y - a.y * b.x)
}

pub struct Camera {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub pan: egui::Vec2,
}

impl Default for Camera {
    fn default() -> Self {
        Self::iso()
    }
}

impl Camera {
    pub fn iso() -> Self {
        Self { yaw: -0.65, pitch: 0.5, zoom: 1.0, pan: egui::Vec2::ZERO }
    }
    pub fn front() -> Self {
        Self { yaw: 0.0, pitch: 0.0, zoom: 1.0, pan: egui::Vec2::ZERO }
    }
    pub fn top() -> Self {
        Self { yaw: 0.0, pitch: std::f32::consts::FRAC_PI_2 - 0.001, zoom: 1.0, pan: egui::Vec2::ZERO }
    }
}

pub struct ViewOptions {
    pub show_model: bool,
    pub show_layers: bool,
}

/// Projection for one frame.
struct Proj {
    cy: f64,
    sy: f64,
    cp: f64,
    sp: f64,
    scale: f64,
    centre: Vec3,
    origin: Pos2,
}

impl Proj {
    /// World point -> (screen position, depth: larger is farther away).
    fn p(&self, v: Vec3) -> (Pos2, f64) {
        let (x, y, z) = (v.x - self.centre.x, v.y - self.centre.y, v.z - self.centre.z);
        let x1 = x * self.cy - y * self.sy;
        let y1 = x * self.sy + y * self.cy;
        let up = z * self.cp + y1 * self.sp;
        let far = y1 * self.cp - z * self.sp;
        (pos2(self.origin.x + (x1 * self.scale) as f32, self.origin.y - (up * self.scale) as f32), far)
    }
    fn pt(&self, x: f64, y: f64, z: f64) -> Pos2 {
        self.p(Vec3::new(x, y, z)).0
    }
}

/// Draw the viewer into `ui`, filling the available space.
pub fn show(
    ui: &mut egui::Ui,
    cam: &mut Camera,
    opts: &ViewOptions,
    mesh: Option<&DisplayMesh>,
    plan: Option<&PrintPlan>,
    selected: usize,
) {
    let size = ui.available_size();
    let (resp, painter) = ui.allocate_painter(size, Sense::click_and_drag());
    let rect = resp.rect;
    painter.rect_filled(rect, 10.0, theme::VIEWER);
    painter.rect_stroke(rect, 10.0, Stroke::new(1.0, theme::BORDER), egui::StrokeKind::Inside);

    // ---- input ----
    if resp.dragged_by(egui::PointerButton::Primary) {
        let d = resp.drag_delta();
        cam.yaw += d.x * 0.008;
        cam.pitch = (cam.pitch + d.y * 0.008).clamp(-1.55, 1.55);
    }
    if resp.dragged_by(egui::PointerButton::Secondary) || resp.dragged_by(egui::PointerButton::Middle) {
        cam.pan += resp.drag_delta();
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            cam.zoom = (cam.zoom * (scroll * 0.002).exp()).clamp(0.1, 40.0);
        }
    }
    if resp.double_clicked() {
        *cam = Camera { yaw: cam.yaw, pitch: cam.pitch, ..Camera::iso() };
    }

    let Some(dm) = mesh else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Import a .step, .stp or .stl file to start",
            egui::FontId::proportional(16.0),
            theme::MUTED,
        );
        return;
    };

    let painter = painter.with_clip_rect(rect.shrink(1.0));
    let pr = Proj {
        cy: (cam.yaw as f64).cos(),
        sy: (cam.yaw as f64).sin(),
        cp: (cam.pitch as f64).cos(),
        sp: (cam.pitch as f64).sin(),
        scale: (rect.width().min(rect.height()) as f64 * 0.8 / dm.diagonal()) * cam.zoom as f64,
        centre: dm.centre(),
        origin: rect.center() + cam.pan,
    };

    // ---- bed grid ----
    draw_grid(&painter, &pr, dm);

    // ---- model (translucent, depth sorted) ----
    if opts.show_model {
        draw_model(&painter, &pr, dm);
    }

    // ---- toolpaths ----
    if let Some(plan) = plan.filter(|p| !p.layers.is_empty()) {
        if opts.show_layers {
            let n = plan.layers.len();
            let every = (n / 45).max(1);
            for (i, l) in plan.layers.iter().enumerate() {
                if i % every != 0 || i == selected {
                    continue;
                }
                for m in l.path.moves.iter().filter(|m| m.kind == MoveKind::Print) {
                    let pts: Vec<Pos2> = m.points.iter().map(|p| pr.pt(p.x, p.y, l.z_mm)).collect();
                    painter.add(Shape::line(pts, Stroke::new(1.0, theme::LAYER)));
                }
            }
        }
        if let Some(l) = plan.layers.get(selected) {
            for m in &l.path.moves {
                let pts: Vec<Pos2> = m.points.iter().map(|p| pr.pt(p.x, p.y, l.z_mm)).collect();
                match m.kind {
                    MoveKind::Print => {
                        painter.add(Shape::line(pts, Stroke::new(3.0, theme::ACCENT)));
                    }
                    MoveKind::Travel => {
                        painter.extend(Shape::dashed_line(&pts, Stroke::new(2.5, theme::TRAVEL), 8.0, 6.0));
                    }
                }
            }
            // Start point (seam).
            if let Some(first) = l.path.moves.first().and_then(|m| m.points.first()) {
                let p = pr.pt(first.x, first.y, l.z_mm);
                painter.circle(p, 5.0, theme::TEXT, Stroke::new(2.0, Color32::WHITE));
            }
        }
    }

    // ---- axis triad + hint ----
    draw_triad(&painter, &pr, rect);
    painter.text(
        rect.right_bottom() + vec2(-12.0, -10.0),
        egui::Align2::RIGHT_BOTTOM,
        "Drag: rotate   Right-drag: pan   Scroll: zoom   Double-click: re-centre",
        egui::FontId::proportional(12.0),
        theme::MUTED,
    );
}

fn draw_grid(painter: &egui::Painter, pr: &Proj, dm: &DisplayMesh) {
    let span = (dm.max.x - dm.min.x).max(dm.max.y - dm.min.y) * 0.75 + 50.0;
    let step = nice_step(span / 6.0);
    let (cx, cy) = ((dm.min.x + dm.max.x) / 2.0, (dm.min.y + dm.max.y) / 2.0);
    let half = (span / step).ceil() * step;
    let z = dm.min.z;
    let (x0, x1, y0, y1) = (cx - half, cx + half, cy - half, cy + half);
    let mut g = x0;
    while g <= x1 + 1e-6 {
        painter.line_segment([pr.pt(g, y0, z), pr.pt(g, y1, z)], Stroke::new(1.0, theme::GRID));
        g += step;
    }
    let mut g = y0;
    while g <= y1 + 1e-6 {
        painter.line_segment([pr.pt(x0, g, z), pr.pt(x1, g, z)], Stroke::new(1.0, theme::GRID));
        g += step;
    }
}

fn nice_step(raw: f64) -> f64 {
    let p = 10f64.powf(raw.log10().floor());
    for m in [1.0, 2.0, 5.0, 10.0] {
        if raw <= m * p {
            return m * p;
        }
    }
    10.0 * p
}

fn draw_model(painter: &egui::Painter, pr: &Proj, dm: &DisplayMesh) {
    let view = pr.view_dir_world();
    let mut order: Vec<(f64, usize)> = Vec::with_capacity(dm.tris.len());
    let mut proj: Vec<[Pos2; 3]> = Vec::with_capacity(dm.tris.len());
    for (i, t) in dm.tris.iter().enumerate() {
        let (a, da) = pr.p(t[0]);
        let (b, db) = pr.p(t[1]);
        let (c, dc) = pr.p(t[2]);
        proj.push([a, b, c]);
        order.push((da + db + dc, i));
    }
    order.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

    let mut mesh = egui::Mesh::default();
    let base = theme::MODEL;
    for (_, i) in order {
        let n = dm.normals[i];
        // Two-sided lighting so surface models look right from both sides.
        let lambert = (n.x * view.x + n.y * view.y + n.z * view.z).abs();
        let shade = 0.55 + 0.45 * lambert;
        let col = Color32::from_rgba_unmultiplied(
            (base.r() as f64 * shade) as u8,
            (base.g() as f64 * shade) as u8,
            (base.b() as f64 * shade) as u8,
            70,
        );
        let idx = mesh.vertices.len() as u32;
        for p in proj[i] {
            mesh.colored_vertex(p, col);
        }
        mesh.add_triangle(idx, idx + 1, idx + 2);
        // egui meshes are limited to u32 indices; split large meshes.
        if mesh.vertices.len() > 60_000 {
            painter.add(Shape::mesh(std::mem::take(&mut mesh)));
        }
    }
    painter.add(Shape::mesh(mesh));
}

impl Proj {
    fn view_dir_world(&self) -> Vec3 {
        // The "far" axis in world coordinates is (sy*cp, cy*cp, -sp).
        // Toward the viewer is its negative.
        Vec3::new(-self.sy * self.cp, -self.cy * self.cp, self.sp)
    }
}

fn draw_triad(painter: &egui::Painter, pr: &Proj, rect: Rect) {
    let o = rect.left_bottom() + vec2(40.0, -40.0);
    let l = 26.0;
    let axes = [
        (Vec3::new(1.0, 0.0, 0.0), Color32::from_rgb(0xC6, 0x28, 0x28), "X"),
        (Vec3::new(0.0, 1.0, 0.0), Color32::from_rgb(0x2E, 0x7D, 0x32), "Y"),
        (Vec3::new(0.0, 0.0, 1.0), Color32::from_rgb(0x15, 0x65, 0xC0), "Z"),
    ];
    for (a, col, name) in axes {
        let x1 = a.x * pr.cy - a.y * pr.sy;
        let y1 = a.x * pr.sy + a.y * pr.cy;
        let up = a.z * pr.cp + y1 * pr.sp;
        let tip = o + vec2((x1 * l) as f32, -(up * l) as f32);
        painter.line_segment([o, tip], Stroke::new(2.0, col));
        painter.text(tip + (tip - o).normalized() * 8.0, egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(11.0), col);
    }
}
