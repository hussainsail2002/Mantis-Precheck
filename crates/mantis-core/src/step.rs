//! STEP (.step / .stp) import via the `truck` CAD kernel.
//!
//! Every shell in the file (closed solids and open surface shells) is
//! tessellated into triangles, so the rest of the pipeline works the same
//! way as for STL.

use crate::mesh::{Mesh, MeshError, Triangle, Vec3};
use truck_meshalgo::prelude::*;
use truck_stepio::r#in::{ruststep, Table};

/// Load a STEP file. `chord_tol_mm` is the maximum distance between the
/// true surface and the triangles; `None` picks one from the part size.
pub fn load_step_str(text: &str, chord_tol_mm: Option<f64>) -> Result<Mesh, MeshError> {
    let exchange = ruststep::parser::parse(text).map_err(|e| MeshError::Parse(format!("STEP: {e}")))?;
    let data = exchange.data.first().ok_or_else(|| MeshError::Parse("STEP file has no DATA section".into()))?;
    let table = Table::from_data_section(data);
    if table.shell.is_empty() {
        return Err(MeshError::Parse("no shells or solids found in the STEP file".into()));
    }

    let mut triangles = Vec::new();
    let mut failed = 0usize;
    for shell in table.shell.values() {
        let shell = match table.to_compressed_shell(shell) {
            Ok(s) => s,
            Err(_) => {
                failed += 1;
                continue;
            }
        };
        let tol = match chord_tol_mm {
            Some(t) => t,
            None => {
                // Coarse pass to size the part, then 0.02 % of its diagonal,
                // kept between 0.05 and 1 mm.
                let pre = shell.robust_triangulation(1.0).to_polygon();
                (pre.bounding_box().diameter() * 2e-4).clamp(0.05, 1.0)
            }
        };
        let poly = shell.robust_triangulation(tol).to_polygon();
        let pos = poly.positions();
        for tri in poly.faces().triangle_iter() {
            let p = |i: usize| {
                let q = pos[tri[i].pos];
                Vec3::new(q.x, q.y, q.z)
            };
            triangles.push(Triangle { v: [p(0), p(1), p(2)] });
        }
    }
    if triangles.is_empty() {
        return Err(MeshError::Parse(format!(
            "could not convert any shape in the STEP file ({failed} shell(s) failed)"
        )));
    }
    Ok(Mesh { triangles })
}

pub fn load_step<P: AsRef<std::path::Path>>(path: P, chord_tol_mm: Option<f64>) -> Result<Mesh, MeshError> {
    let text = std::fs::read_to_string(path)?;
    load_step_str(&text, chord_tol_mm)
}
