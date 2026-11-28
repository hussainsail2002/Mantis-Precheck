//! Planar slicing: intersect the mesh with a horizontal plane and chain the
//! resulting segments into closed contours (cross-section outlines).

use crate::mesh::{Mesh, Vec3};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct P2 {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Contour {
    pub points: Vec<P2>,
    /// False when the mesh had a gap and the loop could not be closed.
    pub closed: bool,
    /// Length of the outline in mm (includes the closing edge when closed).
    pub length_mm: f64,
    /// Enclosed area in mm² (0 for open contours).
    pub area_mm2: f64,
    /// True when this loop sits inside another loop (a hole / inner wall).
    pub is_hole: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct CrossSection {
    pub z: f64,
    pub contours: Vec<Contour>,
}

impl CrossSection {
    /// Total outline length of every contour, in mm.
    pub fn perimeter_mm(&self) -> f64 {
        self.contours.iter().map(|c| c.length_mm).sum()
    }
    pub fn outer_count(&self) -> usize {
        self.contours.iter().filter(|c| !c.is_hole).count()
    }
    pub fn hole_count(&self) -> usize {
        self.contours.iter().filter(|c| c.is_hole).count()
    }
    pub fn open_count(&self) -> usize {
        self.contours.iter().filter(|c| !c.closed).count()
    }
    /// The machine needs one unbroken path per layer. That is only possible
    /// without extra planning when the layer is exactly one closed loop.
    pub fn is_single_continuous_loop(&self) -> bool {
        self.contours.len() == 1 && self.contours[0].closed
    }
}

/// Grid used to merge segment endpoints that should be the same point.
const SNAP: f64 = 1e-5; // mm

type Key = (i64, i64);
fn key(p: P2) -> Key {
    ((p.x / SNAP).round() as i64, (p.y / SNAP).round() as i64)
}

/// Intersection of the edge a-b with plane z. Endpoints are ordered so the
/// shared edge of two neighbouring triangles gives a bit-identical point.
fn edge_cut(a: Vec3, b: Vec3, z: f64) -> P2 {
    let (a, b) = if (a.x, a.y, a.z) <= (b.x, b.y, b.z) { (a, b) } else { (b, a) };
    let t = (z - a.z) / (b.z - a.z);
    P2 { x: a.x + t * (b.x - a.x), y: a.y + t * (b.y - a.y) }
}

/// Slice the mesh at height `z` and return the cross-section outlines.
pub fn slice_at(mesh: &Mesh, z: f64) -> CrossSection {
    // 1. Triangle/plane intersection -> segments.
    // A vertex exactly on the plane counts as "below". This keeps the topology
    // consistent between neighbouring triangles and ignores flat faces lying
    // in the plane.
    let mut segments: Vec<(P2, P2)> = Vec::new();
    for tri in &mesh.triangles {
        let above: [bool; 3] = [tri.v[0].z > z, tri.v[1].z > z, tri.v[2].z > z];
        let n_above = above.iter().filter(|&&a| a).count();
        if n_above == 0 || n_above == 3 {
            continue;
        }
        let mut pts = Vec::with_capacity(2);
        for i in 0..3 {
            let j = (i + 1) % 3;
            if above[i] != above[j] {
                pts.push(edge_cut(tri.v[i], tri.v[j], z));
            }
        }
        if pts.len() == 2 && key(pts[0]) != key(pts[1]) {
            segments.push((pts[0], pts[1]));
        }
    }

    // 2. Chain segments into loops using an endpoint adjacency map.
    let mut adj: HashMap<Key, Vec<usize>> = HashMap::new();
    for (i, (a, b)) in segments.iter().enumerate() {
        adj.entry(key(*a)).or_default().push(i);
        adj.entry(key(*b)).or_default().push(i);
    }
    let mut used = vec![false; segments.len()];
    let mut raw: Vec<(Vec<P2>, bool)> = Vec::new();

    for start in 0..segments.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let (a, b) = segments[start];
        let mut pts = vec![a, b];
        let start_key = key(a);
        let mut closed = false;

        // Walk forward from b.
        loop {
            let tail = *pts.last().unwrap();
            let k = key(tail);
            if k == start_key && pts.len() > 2 {
                pts.pop();
                closed = true;
                break;
            }
            let next = adj.get(&k).and_then(|v| v.iter().copied().find(|&s| !used[s]));
            let Some(s) = next else { break };
            used[s] = true;
            let (sa, sb) = segments[s];
            pts.push(if key(sa) == k { sb } else { sa });
        }

        // Open chain: also walk backwards from a so we get the whole piece.
        if !closed {
            loop {
                let head = pts[0];
                let k = key(head);
                let next = adj.get(&k).and_then(|v| v.iter().copied().find(|&s| !used[s]));
                let Some(s) = next else { break };
                used[s] = true;
                let (sa, sb) = segments[s];
                pts.insert(0, if key(sa) == k { sb } else { sa });
            }
        }
        raw.push((simplify_collinear(pts, closed), closed));
    }

    // 3. Measure and classify (outer vs hole by containment depth).
    let mut contours: Vec<Contour> = raw
        .into_iter()
        .filter(|(p, _)| p.len() >= 2)
        .map(|(points, closed)| {
            let length_mm = polyline_length(&points, closed);
            let area_mm2 = if closed { signed_area(&points).abs() } else { 0.0 };
            Contour { points, closed, length_mm, area_mm2, is_hole: false }
        })
        .collect();

    let probes: Vec<P2> = contours.iter().map(|c| c.points[0]).collect();
    for (i, probe) in probes.iter().enumerate() {
        let depth = contours
            .iter()
            .enumerate()
            .filter(|(j, c)| *j != i && c.closed && point_in_polygon(*probe, &c.points))
            .count();
        contours[i].is_hole = depth % 2 == 1;
    }
    // Normalise winding: outer loops counter-clockwise, holes clockwise.
    // With this rule the material is always on the LEFT of the travel
    // direction, which the bead offset relies on.
    for c in contours.iter_mut().filter(|c| c.closed) {
        let ccw = signed_area(&c.points) > 0.0;
        if ccw == c.is_hole {
            c.points.reverse();
        }
    }
    // Largest first, so the main outline is always contours[0].
    contours.sort_by(|a, b| b.area_mm2.partial_cmp(&a.area_mm2).unwrap());

    CrossSection { z, contours }
}

/// Remove points that lie on a straight line between neighbours. STL
/// triangulation often adds many of these; they do not change the length
/// but bloat the toolpath.
fn simplify_collinear(pts: Vec<P2>, closed: bool) -> Vec<P2> {
    if pts.len() < 3 {
        return pts;
    }
    let n = pts.len();
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let is_end = !closed && (i == 0 || i == n - 1);
        if is_end {
            out.push(pts[i]);
            continue;
        }
        let p = pts[(i + n - 1) % n];
        let c = pts[i];
        let q = pts[(i + 1) % n];
        let cross = (c.x - p.x) * (q.y - c.y) - (c.y - p.y) * (q.x - c.x);
        let scale = dist(p, c) * dist(c, q);
        if scale == 0.0 || (cross / scale).abs() > 1e-9 {
            out.push(c);
        }
    }
    out
}

fn dist(a: P2, b: P2) -> f64 {
    ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt()
}

pub fn polyline_length(pts: &[P2], closed: bool) -> f64 {
    let mut l: f64 = pts.windows(2).map(|w| dist(w[0], w[1])).sum();
    if closed && pts.len() > 2 {
        l += dist(*pts.last().unwrap(), pts[0]);
    }
    l
}

pub fn signed_area(pts: &[P2]) -> f64 {
    let n = pts.len();
    let mut a = 0.0;
    for i in 0..n {
        let (p, q) = (pts[i], pts[(i + 1) % n]);
        a += p.x * q.y - q.x * p.y;
    }
    a * 0.5
}

pub fn point_in_polygon(p: P2, poly: &[P2]) -> bool {
    let mut inside = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}
