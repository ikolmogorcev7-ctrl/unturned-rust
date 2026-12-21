//! CPU-only checks. The application does not register either pass here.
#[path = "../src/renderer/vision_lut/tests.rs"]
mod tests;
#[path = "../src/renderer/vision_grade.rs"]
pub mod vision_grade;
#[path = "../src/renderer/vision_lut.rs"]
pub mod vision_lut;
