//! Turn a cross-section into the path the robot follows in one layer.
//!
//! * Solid model: the bead runs inside the solid, so each outline is moved
//!   inward by half the bead width (the nozzle centreline).
//! * Surface model: the surface IS the bead centreline, so the outline is
//!   used as it is.
//!
//! When a layer has more than one loop (holes or separate islands) the loops
//! are joined with travel moves (non-printing), which the UI shows in a
//! different colour.

use crate::slicer::{point_in_polygon, polyline_length, signed_area, CrossSection, P2};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum ModelType {
    /// Closed solid. Bead is placed inside, offset by half the bead width.
    #[default]
    Solid,
    /// Surface (zero thickness). Bead is centred on the surface.
    Surface,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MoveKind {
    Print,
    Travel,
}

#[derive(Debug, Clone, Serialize)]
pub struct Move {
    pub kind: MoveKind,
    pub points: Vec<P2>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub enum PathWarning {
    /// A feature is narrower than the bead; that loop was dropped.
    FeatureThinnerThanBead { dropped_loops: usize },
    /// The layer needs travel (non-print) moves between loops.
    TravelMoves { count: usize, length_mm: f64 },
    /// Solid model but a loop is not closed: the mesh has a gap here.
    OpenLoopInSolid { count: usize },
}

#[derive(Debug, Clone, Serialize)]
pub struct LayerPath {
    pub z: f64,
    pub moves: Vec<Move>,
    pub print_length_mm: f64,
    pub travel_length_mm: f64,
    pub warnings: Vec<PathWarning>,
}

impl LayerPath {
    pub fn total_length_mm(&self) -> f64 {
        self.print_length_mm + self.travel_length_mm
    }
    pub fn end_point(&self) -> Option<P2> {
        self.moves.last().and_then(|m| m.points.last().copied())
    }
    pub fn is_empty(&self) -> bool {
        self.print_length_mm <= 0.0
    }
}

/// One loop ready to print: points in print order and whether it closes.
struct Piece {
    points: Vec<P2>,
    closed: bool,
}

/// Build the toolpath for one layer.
/// `start_near` is where the robot is (end of the previous layer), so the
/// seam stays in one place from layer to layer.
pub fn layer_path(
    cs: &CrossSection,
    model: ModelType,
    bead_width_mm: f64,
    layer_index: usize,
    start_near: Option<P2>,
) -> LayerPath {
    let mut warnings = Vec::new();
    let mut pieces: Vec<Piece> = Vec::new();
    let mut dropped = 0;
    let mut open_in_solid = 0;

    for c in &cs.contours {
        match model {
            ModelType::Solid => {
                if !c.closed {
                    open_in_solid += 1;
                    continue;
                }
                match offset_left(&c.points, bead_width_mm / 2.0) {
                    Some(p) => pieces.push(Piece { points: p, closed: true }),
                    None => dropped += 1,
                }
            }
            ModelType::Surface => {
                let mut pts = c.points.clone();
                // Open surface paths alternate direction each layer so the
                // robot does not have to travel back to the same end.
                if !c.closed && layer_index % 2 == 1 {
                    pts.reverse();
                }
                pieces.push(Piece { points: pts, closed: c.closed });
            }
        }
    }
    if dropped > 0 {
        warnings.push(PathWarning::FeatureThinnerThanBead { dropped_loops: dropped });
    }
    if open_in_solid > 0 {
        warnings.push(PathWarning::OpenLoopInSolid { count: open_in_solid });
    }

    // Order pieces: nearest-neighbour from the current position.
    let mut moves = Vec::new();
    let mut pos = start_near.or_else(|| pieces.first().map(|p| p.points[0]));
    let mut remaining: Vec<Piece> = pieces;
    let (mut print_len, mut travel_len, mut travels) = (0.0, 0.0, 0usize);

    while !remaining.is_empty() {
        let here = pos.unwrap();
        // Find the piece (and entry point) closest to where we are.
        let mut best = (0usize, 0usize, false, f64::MAX); // (piece, vertex, reverse_open, dist)
        for (pi, p) in remaining.iter().enumerate() {
            if p.closed {
                for (vi, v) in p.points.iter().enumerate() {
                    let d = d2(here, *v);
                    if d < best.3 {
                        best = (pi, vi, false, d);
                    }
                }
            } else {
                let (a, b) = (p.points[0], *p.points.last().unwrap());
                if d2(here, a) < best.3 {
                    best = (pi, 0, false, d2(here, a));
                }
                if d2(here, b) < best.3 {
                    best = (pi, 0, true, d2(here, b));
                }
            }
        }
        let piece = remaining.remove(best.0);
        let mut pts = piece.points;
        if piece.closed {
            pts.rotate_left(best.1);
            pts.push(pts[0]); // close the loop
        } else if best.2 {
            pts.reverse();
        }

        // Travel from the end of the last print move to this piece.
        if !moves.is_empty() {
            let t = vec![here, pts[0]];
            let tl = polyline_length(&t, false);
            if tl > 1e-6 {
                travel_len += tl;
                travels += 1;
                moves.push(Move { kind: MoveKind::Travel, points: t });
            }
        }
        print_len += polyline_length(&pts, false);
        pos = pts.last().copied();
        moves.push(Move { kind: MoveKind::Print, points: pts });
    }
    if travels > 0 {
        warnings.push(PathWarning::TravelMoves { count: travels, length_mm: travel_len });
    }

    LayerPath { z: cs.z, moves, print_length_mm: print_len, travel_length_mm: travel_len, warnings }
}

fn d2(a: P2, b: P2) -> f64 {
    (a.x - b.x).powi(2) + (a.y - b.y).powi(2)
}

/// Offset a closed loop to its LEFT by `d` (into the material, given the
/// winding rule in the slicer). Mitred corners, miter capped at 4·d.
/// Returns None when the loop collapses (feature thinner than 2·d).
pub fn offset_left(pts: &[P2], d: f64) -> Option<Vec<P2>> {
    let n = pts.len();
    if n < 3 {
        return None;
    }
    if d <= 0.0 {
        return Some(pts.to_vec());
    }
    let left_normal = |a: P2, b: P2| {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let l = (dx * dx + dy * dy).sqrt();
        if l == 0.0 { (0.0, 0.0) } else { (-dy / l, dx / l) }
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let prev = pts[(i + n - 1) % n];
        let cur = pts[i];
        let next = pts[(i + 1) % n];
        let n1 = left_normal(prev, cur);
        let n2 = left_normal(cur, next);
        let (bx, by) = (n1.0 + n2.0, n1.1 + n2.1);
        let bl = (bx * bx + by * by).sqrt();
        let (mx, my, m) = if bl < 1e-9 {
            (n1.0, n1.1, d) // 180° turn: just use the edge normal
        } else {
            let (ux, uy) = (bx / bl, by / bl);
            let cos_half = ux * n1.0 + uy * n1.1;
            (ux, uy, (d / cos_half.max(1e-9)).min(4.0 * d))
        };
        out.push(P2 { x: cur.x + mx * m, y: cur.y + my * m });
    }
    // Collapse checks: winding must not flip, and every offset point must
    // still be inside the original outer loop (or outside the original hole).
    let a0 = signed_area(pts);
    let a1 = signed_area(&out);
    if a0.signum() != a1.signum() || a1.abs() < 1e-6 {
        return None;
    }
    if a0 > 0.0 {
        // Outer loop must shrink.
        if a1.abs() >= a0.abs() || out.iter().any(|p| !point_in_polygon(*p, pts)) {
            return None;
        }
    } else if a1.abs() <= a0.abs() {
        // Hole must grow.
        return None;
    }
    Some(out)
}
