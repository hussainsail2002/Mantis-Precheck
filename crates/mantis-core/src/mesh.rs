//! Triangle mesh loading (STL, binary and ASCII).
//!
//! All coordinates are assumed to be in millimetres, Z up, which matches
//! what most CAD packages export for STL.

use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Triangle {
    pub v: [Vec3; 3],
}

#[derive(Debug, Clone, Copy)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl Bounds {
    pub fn size(&self) -> Vec3 {
        Vec3::new(
            self.max.x - self.min.x,
            self.max.y - self.min.y,
            self.max.z - self.min.z,
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct Mesh {
    pub triangles: Vec<Triangle>,
}

#[derive(Debug)]
pub enum MeshError {
    Io(std::io::Error),
    Parse(String),
    Empty,
}

impl std::fmt::Display for MeshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MeshError::Io(e) => write!(f, "could not read file: {e}"),
            MeshError::Parse(m) => write!(f, "could not parse STL: {m}"),
            MeshError::Empty => write!(f, "the file contains no triangles"),
        }
    }
}

impl std::error::Error for MeshError {}

impl From<std::io::Error> for MeshError {
    fn from(e: std::io::Error) -> Self {
        MeshError::Io(e)
    }
}

impl Mesh {
    /// Load STL or STEP, chosen by file extension.
    pub fn load<P: AsRef<Path>>(path: P) -> Result<Self, MeshError> {
        let ext = path
            .as_ref()
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "step" | "stp" => crate::step::load_step(path, None),
            "stl" => Self::load_stl(path),
            other => Err(MeshError::Parse(format!(
                "unsupported file type '.{other}' (use .stl, .step or .stp)"
            ))),
        }
    }

    pub fn load_stl<P: AsRef<Path>>(path: P) -> Result<Self, MeshError> {
        let bytes = fs::read(path)?;
        Self::from_stl_bytes(&bytes)
    }

    /// Parse STL from memory. Detects binary vs ASCII automatically.
    pub fn from_stl_bytes(bytes: &[u8]) -> Result<Self, MeshError> {
        let mesh = if looks_binary(bytes) {
            parse_binary(bytes)?
        } else {
            parse_ascii(bytes)?
        };
        if mesh.triangles.is_empty() {
            return Err(MeshError::Empty);
        }
        Ok(mesh)
    }

    pub fn bounds(&self) -> Bounds {
        let mut min = Vec3::new(f64::MAX, f64::MAX, f64::MAX);
        let mut max = Vec3::new(f64::MIN, f64::MIN, f64::MIN);
        for t in &self.triangles {
            for p in &t.v {
                min.x = min.x.min(p.x);
                min.y = min.y.min(p.y);
                min.z = min.z.min(p.z);
                max.x = max.x.max(p.x);
                max.y = max.y.max(p.y);
                max.z = max.z.max(p.z);
            }
        }
        Bounds { min, max }
    }

    /// Shift the mesh so it sits on the bed (min Z = 0).
    pub fn drop_to_bed(&mut self) {
        let dz = self.bounds().min.z;
        for t in &mut self.triangles {
            for p in &mut t.v {
                p.z -= dz;
            }
        }
    }

    /// Multiply every coordinate (e.g. 25.4 for a model exported in inches).
    pub fn scale(&mut self, factor: f64) {
        for t in &mut self.triangles {
            for p in &mut t.v {
                p.x *= factor;
                p.y *= factor;
                p.z *= factor;
            }
        }
    }

    /// Write a binary STL (used by tests and for exporting processed meshes).
    pub fn to_binary_stl(&self) -> Vec<u8> {
        let mut out = vec![0u8; 80];
        out.extend_from_slice(&(self.triangles.len() as u32).to_le_bytes());
        for t in &self.triangles {
            out.extend_from_slice(&[0u8; 12]); // normal, recomputed by readers
            for p in &t.v {
                for c in [p.x, p.y, p.z] {
                    out.extend_from_slice(&(c as f32).to_le_bytes());
                }
            }
            out.extend_from_slice(&[0u8; 2]);
        }
        out
    }
}

fn looks_binary(bytes: &[u8]) -> bool {
    if bytes.len() < 84 {
        return false;
    }
    let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
    // Exact size match is the reliable test; some binary files start with "solid".
    84 + n * 50 == bytes.len() || !bytes.starts_with(b"solid")
}

fn parse_binary(bytes: &[u8]) -> Result<Mesh, MeshError> {
    let n = u32::from_le_bytes([bytes[80], bytes[81], bytes[82], bytes[83]]) as usize;
    if bytes.len() < 84 + n * 50 {
        return Err(MeshError::Parse(format!(
            "binary STL says {n} triangles but the file is too short"
        )));
    }
    let f = |o: usize| f32::from_le_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]]) as f64;
    let mut triangles = Vec::with_capacity(n);
    for i in 0..n {
        let base = 84 + i * 50 + 12; // skip normal
        let mut v = [Vec3::new(0.0, 0.0, 0.0); 3];
        for (k, vk) in v.iter_mut().enumerate() {
            let o = base + k * 12;
            *vk = Vec3::new(f(o), f(o + 4), f(o + 8));
        }
        triangles.push(Triangle { v });
    }
    Ok(Mesh { triangles })
}

fn parse_ascii(bytes: &[u8]) -> Result<Mesh, MeshError> {
    let text = std::str::from_utf8(bytes).map_err(|_| MeshError::Parse("not valid text".into()))?;
    let mut triangles = Vec::new();
    let mut verts: Vec<Vec3> = Vec::with_capacity(3);
    for line in text.lines() {
        let mut it = line.split_whitespace();
        match it.next() {
            Some("vertex") => {
                let nums: Vec<f64> = it
                    .take(3)
                    .map(|s| s.parse::<f64>())
                    .collect::<Result<_, _>>()
                    .map_err(|e| MeshError::Parse(format!("bad vertex '{line}': {e}")))?;
                if nums.len() != 3 {
                    return Err(MeshError::Parse(format!("bad vertex '{line}'")));
                }
                verts.push(Vec3::new(nums[0], nums[1], nums[2]));
            }
            Some("endfacet") => {
                if verts.len() != 3 {
                    return Err(MeshError::Parse("facet without exactly 3 vertices".into()));
                }
                triangles.push(Triangle { v: [verts[0], verts[1], verts[2]] });
                verts.clear();
            }
            _ => {}
        }
    }
    Ok(Mesh { triangles })
}

/// Simple primitives, used for tests and for a "demo part" in the UI.
pub mod primitives {
    use super::*;

    /// Axis-aligned box from (0,0,0) to (x,y,z).
    pub fn cuboid(x: f64, y: f64, z: f64) -> Mesh {
        let p = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(x, 0.0, 0.0),
            Vec3::new(x, y, 0.0),
            Vec3::new(0.0, y, 0.0),
            Vec3::new(0.0, 0.0, z),
            Vec3::new(x, 0.0, z),
            Vec3::new(x, y, z),
            Vec3::new(0.0, y, z),
        ];
        let faces = [
            [0, 2, 1], [0, 3, 2], // bottom
            [4, 5, 6], [4, 6, 7], // top
            [0, 1, 5], [0, 5, 4], // front
            [1, 2, 6], [1, 6, 5], // right
            [2, 3, 7], [2, 7, 6], // back
            [3, 0, 4], [3, 4, 7], // left
        ];
        Mesh {
            triangles: faces
                .iter()
                .map(|f| Triangle { v: [p[f[0]], p[f[1]], p[f[2]]] })
                .collect(),
        }
    }

    /// Frustum (cone section) centred on the origin. r_top == r_bottom gives a cylinder.
    pub fn frustum(r_bottom: f64, r_top: f64, h: f64, segments: usize) -> Mesh {
        let mut tris = Vec::new();
        let ring = |r: f64, z: f64, i: usize| {
            let a = std::f64::consts::TAU * (i % segments) as f64 / segments as f64;
            Vec3::new(r * a.cos(), r * a.sin(), z)
        };
        let cb = Vec3::new(0.0, 0.0, 0.0);
        let ct = Vec3::new(0.0, 0.0, h);
        for i in 0..segments {
            let (b0, b1) = (ring(r_bottom, 0.0, i), ring(r_bottom, 0.0, i + 1));
            let (t0, t1) = (ring(r_top, h, i), ring(r_top, h, i + 1));
            tris.push(Triangle { v: [b0, b1, t1] });
            tris.push(Triangle { v: [b0, t1, t0] });
            tris.push(Triangle { v: [cb, b1, b0] });
            tris.push(Triangle { v: [ct, t0, t1] });
        }
        Mesh { triangles: tris }
    }
}
