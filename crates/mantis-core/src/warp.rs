//! Warp risk of the base layers and where to put hold-down tabs.
//!
//! This is a fast geometric estimate, not a stress analysis. It ranks the
//! points of the first layer by how likely they are to lift, using what is
//! known about warping in large-format extrusion:
//!
//! * The part shrinks as it cools. Shrinkage adds up over distance, so the
//!   farther a point is from the middle of the footprint, the more it is
//!   pulled (lever arm). Separate islands (joined only by travel moves)
//!   each shrink about their own middle.
//! * Fibre-filled beads shrink less along the bead than across it, so the
//!   part of the lever arm that runs across the bead counts more
//!   (`anisotropy`).
//! * Sharp outside corners lift first. Inside corners (and hole outlines)
//!   are held by the material around them.
//! * Free ends of open walls (Surface mode) have nothing holding them.
//!
//! risk = size × lever^0.7 × (0.45 + 0.55 × max(corner, free end)) × material
//! factor, capped at 1. A corner's effect fades along the edge over about
//! 8 bead widths.
//!
//! Tabs: the highest-risk points first (at least `min_tab_spacing_mm` apart),
//! then extra tabs so no stretch of an outer outline longer than
//! `max_tab_spacing_mm` is left without one.

use crate::slicer::{point_in_polygon, P2};
use crate::speeds::PrintPlan;
use crate::toolpath::MoveKind;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WarpSettings {
    /// Layers up to this height above the bed count as the base, mm.
    pub base_height_mm: f64,
    /// No stretch of outer outline longer than this without a tab, mm.
    pub max_tab_spacing_mm: f64,
    /// Tabs are at least this far apart, mm.
    pub min_tab_spacing_mm: f64,
    /// Points at or above this risk always get a tab (0..1).
    pub tab_threshold: f64,
    /// Shrinkage across the bead ÷ shrinkage along the bead.
    pub anisotropy: f64,
    /// Footprint size (centre to farthest point, mm) at which the risk
    /// scale reaches full; smaller parts score lower.
    pub reference_length_mm: f64,
}

impl Default for WarpSettings {
    fn default() -> Self {
        Self {
            base_height_mm: 30.0,
            max_tab_spacing_mm: 400.0,
            min_tab_spacing_mm: 150.0,
            tab_threshold: 0.6,
            anisotropy: 2.0,
            reference_length_mm: 600.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct WarpPoint {
    pub p: P2,
    /// 0 (safe) .. 1 (lifts first).
    pub risk: f64,
}

/// One coloured piece of a base layer, for drawing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct WarpSegment {
    pub a: P2,
    pub b: P2,
    pub risk: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum WarpLevel {
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize)]
pub struct WarpMap {
    /// Samples along the first layer's print path.
    pub points: Vec<WarpPoint>,
    /// Base layers (z, segments) coloured by risk.
    pub layers: Vec<(f64, Vec<WarpSegment>)>,
    /// Suggested hold-down tab positions on the first layer.
    pub tabs: Vec<WarpPoint>,
    pub max_risk: f64,
    pub level: WarpLevel,
    /// Centre of the footprint (lever arms are measured from here).
    pub centre: P2,
    pub first_z: f64,
}

fn d(a: P2, b: P2) -> f64 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

fn lerp(a: P2, b: P2, t: f64) -> P2 {
    P2 { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t }
}

/// One print polyline of the first layer.
struct Line {
    pts: Vec<P2>,
    closed: bool,
    /// Inside another loop (hole / inner wall): held by the material around it.
    hole: bool,
    /// +1 if the loop runs counter-clockwise, -1 clockwise (closed only).
    orient: f64,
    /// Index of the outer line this belongs to (itself if outer).
    island: usize,
}

/// Evenly spaced points along a polyline, with cumulative distance.
fn resample(pts: &[P2], closed: bool, step: f64) -> Vec<(P2, f64)> {
    let mut v: Vec<P2> = pts.to_vec();
    if closed && v.len() > 2 && d(v[0], *v.last().unwrap()) > 1e-6 {
        v.push(v[0]);
    }
    let mut out = vec![(v[0], 0.0)];
    let (mut s, mut next) = (0.0, step);
    for w in v.windows(2) {
        let l = d(w[0], w[1]);
        while next <= s + l + 1e-9 && l > 0.0 {
            out.push((lerp(w[0], w[1], (next - s) / l), next));
            next += step;
        }
        s += l;
    }
    if closed {
        // Drop a last sample that sits on top of the first.
        if out.len() > 2 && s - out.last().unwrap().1 < step * 0.5 {
            out.pop();
        }
    } else if s - out.last().unwrap().1 > 1e-6 {
        out.push((*v.last().unwrap(), s));
    }
    out
}

/// Polyline point at arc length `s` (wraps for closed lines).
fn at_length(samples: &[(P2, f64)], total: f64, closed: bool, s: f64) -> P2 {
    let s = if closed { s.rem_euclid(total) } else { s.clamp(0.0, total) };
    let i = samples.partition_point(|x| x.1 <= s).saturating_sub(1);
    let (a, sa) = samples[i];
    let (b, sb) = if i + 1 < samples.len() { samples[i + 1] } else if closed { (samples[0].0, total) } else { return a };
    if sb - sa < 1e-9 { a } else { lerp(a, b, (s - sa) / (sb - sa)) }
}

/// Build the warp map. `material_factor` scales the risk (1 = as computed;
/// a material that warped more than expected gets > 1).
pub fn warp_map(plan: &PrintPlan, ws: &WarpSettings, material_factor: f64) -> Option<WarpMap> {
    let first = plan.layers.iter().find(|l| !l.path.is_empty())?;
    let bead = plan.settings.bead_width_mm.max(0.1);
    let step = (bead * 1.5).clamp(2.0, 25.0);

    // First-layer print lines.
    let raw: Vec<(Vec<P2>, bool)> = first
        .path
        .moves
        .iter()
        .filter(|m| m.kind == MoveKind::Print && m.points.len() > 1)
        .map(|m| {
            let p = &m.points;
            let closed = p.len() > 3 && d(p[0], *p.last().unwrap()) < bead * 0.5;
            (p.clone(), closed)
        })
        .collect();
    if raw.is_empty() {
        return None;
    }
    let area = |q: &[P2]| crate::slicer::signed_area(q).abs();
    let mut lines: Vec<Line> = raw
        .iter()
        .enumerate()
        .map(|(i, (pts, closed))| {
            let probe = pts[0];
            let containers: Vec<usize> = raw
                .iter()
                .enumerate()
                .filter(|(j, (q, c))| *j != i && *c && point_in_polygon(probe, q))
                .map(|(j, _)| j)
                .collect();
            let orient = if *closed { crate::slicer::signed_area(pts).signum() } else { 0.0 };
            let hole = containers.len() % 2 == 1;
            // A hole belongs to the smallest loop around it.
            let island = if hole {
                containers.iter().copied().min_by(|a, b| area(&raw[*a].0).partial_cmp(&area(&raw[*b].0)).unwrap()).unwrap()
            } else {
                i
            };
            Line { pts: pts.clone(), closed: *closed, hole, orient, island }
        })
        .collect();
    // A hole inside a hole (an island inside a hole) is its own island.
    for i in 0..lines.len() {
        if lines[i].hole && lines[lines[i].island].hole {
            lines[i].island = i;
        }
    }

    // Centre of each island: length-weighted centroid of its outer line.
    let centroid = |pts: &[P2]| {
        let (mut cx, mut cy, mut tot) = (0.0, 0.0, 0.0);
        for w in pts.windows(2) {
            let len = d(w[0], w[1]);
            cx += (w[0].x + w[1].x) * 0.5 * len;
            cy += (w[0].y + w[1].y) * 0.5 * len;
            tot += len;
        }
        if tot > 0.0 { Some(P2 { x: cx / tot, y: cy / tot }) } else { None }
    };
    let island_centre: Vec<P2> = lines.iter().map(|l| centroid(&lines[l.island].pts).unwrap_or(l.pts[0])).collect();
    let all: Vec<P2> = lines.iter().filter(|l| !l.hole).flat_map(|l| l.pts.iter().copied()).collect();
    let centre = centroid(&all)?;

    // Per sample: lever arm, corner, free end.
    struct S {
        p: P2,
        s: f64,
        line: usize,
        lever: f64,
        shape: f64,
    }
    let mut samples: Vec<S> = Vec::new();
    let mut line_samples: Vec<(Vec<(P2, f64)>, f64)> = Vec::new();
    let window = (bead * 2.0).max(step * 1.5); // look this far either side for a corner
    let end_reach = bead * 10.0;
    for (li, l) in lines.iter().enumerate() {
        let rs = resample(&l.pts, l.closed, step);
        let total = {
            let mut v = l.pts.clone();
            if l.closed {
                v.push(v[0]);
            }
            crate::slicer::polyline_length(&v, false)
        };
        for &(p, s) in &rs {
            let a = at_length(&rs, total, l.closed, s - window);
            let b = at_length(&rs, total, l.closed, s + window);
            // Bead direction here.
            let (tx, ty) = {
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let n = (dx * dx + dy * dy).sqrt().max(1e-9);
                (dx / n, dy / n)
            };
            // Lever arm with across-bead part weighted by anisotropy.
            let c = island_centre[li];
            let (rx, ry) = (p.x - c.x, p.y - c.y);
            let along = rx * tx + ry * ty;
            let across = -rx * ty + ry * tx;
            let k = ws.anisotropy.max(1.0);
            let lever = ((along / k).powi(2) + across.powi(2)).sqrt();

            // Turning angle over the window; positive = outside corner.
            let corner = if l.hole {
                0.0
            } else {
                let (ux, uy) = (p.x - a.x, p.y - a.y);
                let (vx, vy) = (b.x - p.x, b.y - p.y);
                let turn = (ux * vy - uy * vx).atan2(ux * vx + uy * vy); // + = left turn
                let convex = if l.closed {
                    turn * l.orient
                } else {
                    // Open wall: a bend is convex on one side and concave on
                    // the other, so count it either way.
                    turn.abs()
                };
                (convex / (PI / 2.0)).clamp(0.0, 1.0)
            };
            let free_end = if l.closed {
                0.0
            } else {
                let to_end = s.min(total - s);
                (1.0 - to_end / end_reach).clamp(0.0, 1.0)
            };
            samples.push(S { p, s, line: li, lever, shape: corner.max(free_end) });
        }
        line_samples.push((rs, total));
    }
    // A corner lifts a stretch of edge around it, not one point: spread each
    // corner's effect along its line, fading over `spread`.
    let spread = (bead * 8.0).max(step * 3.0);
    let raw_shape: Vec<f64> = samples.iter().map(|s| s.shape).collect();
    for i in 0..samples.len() {
        let li = samples[i].line;
        let (closed, total) = (lines[li].closed, line_samples[li].1);
        let mut best = raw_shape[i];
        for j in 0..samples.len() {
            if samples[j].line != li || raw_shape[j] <= best {
                continue;
            }
            let mut ds = (samples[i].s - samples[j].s).abs();
            if closed {
                ds = ds.min(total - ds);
            }
            best = best.max(raw_shape[j] * (-ds / spread).exp());
        }
        samples[i].shape = best;
    }
    let max_lever = samples.iter().map(|s| s.lever).fold(0.0, f64::max).max(1e-9);
    let size = (max_lever / ws.reference_length_mm.max(1.0)).clamp(0.25, 1.0);
    let risk_of = |s: &S| (size * (s.lever / max_lever).powf(0.7) * (0.45 + 0.55 * s.shape) * material_factor).clamp(0.0, 1.0);
    let points: Vec<WarpPoint> = samples.iter().map(|s| WarpPoint { p: s.p, risk: risk_of(s) }).collect();
    let max_risk = points.iter().map(|p| p.risk).fold(0.0, f64::max);

    // Tabs: highest risk first, kept apart.
    let mut order: Vec<usize> = (0..points.len()).filter(|&i| !lines[samples[i].line].hole).collect();
    order.sort_by(|a, b| points[*b].risk.partial_cmp(&points[*a].risk).unwrap());
    let mut tab_idx: Vec<usize> = Vec::new();
    for &i in &order {
        if points[i].risk < ws.tab_threshold {
            break;
        }
        if tab_idx.iter().all(|&j| d(points[i].p, points[j].p) >= ws.min_tab_spacing_mm) {
            tab_idx.push(i);
        }
    }
    // Fill gaps along each outer line: walk it and add the riskiest point in
    // any stretch longer than the max spacing.
    for (li, l) in lines.iter().enumerate() {
        if l.hole {
            continue;
        }
        let (_, total) = &line_samples[li];
        let idx: Vec<usize> = (0..samples.len()).filter(|&i| samples[i].line == li).collect();
        if idx.is_empty() {
            continue;
        }
        // Open walls always get both ends held.
        if !l.closed {
            for &e in [idx[0], *idx.last().unwrap()].iter() {
                if tab_idx.iter().all(|&j| d(points[e].p, points[j].p) >= bead * 3.0) {
                    tab_idx.push(e);
                }
            }
        }
        loop {
            let mut on: Vec<f64> = tab_idx.iter().filter(|&&j| samples[j].line == li).map(|&j| samples[j].s).collect();
            on.sort_by(|a, b| a.partial_cmp(b).unwrap());
            // Gaps between neighbouring tabs (wrapping for closed lines).
            let mut gaps: Vec<(f64, f64)> = Vec::new();
            if on.is_empty() {
                gaps.push((0.0, *total));
            } else {
                for w in on.windows(2) {
                    gaps.push((w[0], w[1]));
                }
                if l.closed {
                    gaps.push((*on.last().unwrap(), on[0] + total));
                } else {
                    gaps.push((0.0, on[0]));
                    gaps.push((*on.last().unwrap(), *total));
                }
            }
            let worst = gaps.into_iter().filter(|(a, b)| b - a > ws.max_tab_spacing_mm + 1e-6).max_by(|x, y| (x.1 - x.0).partial_cmp(&(y.1 - y.0)).unwrap());
            let Some((a, b)) = worst else { break };
            // Spread the needed tabs evenly over the gap, each moved to the
            // riskiest point near its slot.
            let n = ((b - a) / ws.max_tab_spacing_mm).ceil() as usize - 1;
            let slot = (b - a) / (n as f64 + 1.0);
            let mut added = false;
            for k in 1..=n {
                let target = a + slot * k as f64;
                let near = |i: usize| {
                    let mut ds = (samples[i].s - target).abs();
                    if l.closed {
                        ds = ds.min((samples[i].s + total - target).abs()).min((samples[i].s - total - target).abs());
                    }
                    ds
                };
                // Nearest sample to the slot, unless a clearly riskier one
                // is close by.
                let nearest_i = idx.iter().copied().min_by(|x, y| near(*x).partial_cmp(&near(*y)).unwrap());
                let riskiest = idx
                    .iter()
                    .copied()
                    .filter(|&i| near(i) <= slot * 0.2)
                    .max_by(|x, y| points[*x].risk.partial_cmp(&points[*y].risk).unwrap());
                let pick = match (nearest_i, riskiest) {
                    (Some(n0), Some(r0)) if points[r0].risk > points[n0].risk + 0.05 => Some(r0),
                    (n0, _) => n0,
                };
                if let Some(i) = pick
                    && !tab_idx.contains(&i)
                {
                    tab_idx.push(i);
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
    }
    let tabs: Vec<WarpPoint> = tab_idx.iter().map(|&i| points[i]).collect();

    // Colour the base layers: each segment takes the risk of the nearest
    // first-layer sample.
    let nearest = |p: P2| {
        points
            .iter()
            .min_by(|a, b| d(a.p, p).partial_cmp(&d(b.p, p)).unwrap())
            .map(|w| w.risk)
            .unwrap_or(0.0)
    };
    let z0 = first.z_mm;
    let bed = z0 - plan.settings.bead_height_mm * 0.5;
    let mut layers = Vec::new();
    for l in plan.layers.iter().filter(|l| !l.path.is_empty() && l.z_mm <= bed + ws.base_height_mm + 1e-6) {
        let mut segs = Vec::new();
        for m in l.path.moves.iter().filter(|m| m.kind == MoveKind::Print) {
            for w in resample(&m.points, false, step).windows(2) {
                let (a, b) = (w[0].0, w[1].0);
                segs.push(WarpSegment { a, b, risk: nearest(lerp(a, b, 0.5)) });
            }
        }
        layers.push((l.z_mm, segs));
    }

    let level = if max_risk >= 0.75 {
        WarpLevel::High
    } else if max_risk >= 0.45 {
        WarpLevel::Medium
    } else {
        WarpLevel::Low
    };
    Some(WarpMap { points, layers, tabs, max_risk, level, centre, first_z: z0 })
}
