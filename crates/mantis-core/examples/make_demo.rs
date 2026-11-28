use mantis_core::mesh::primitives::frustum;
fn main() {
    let m = frustum(500.0, 250.0, 400.0, 180); // 1 m dia base tapering to 0.5 m, 400 mm tall
    std::fs::write("demo_column.stl", m.to_binary_stl()).unwrap();
}
