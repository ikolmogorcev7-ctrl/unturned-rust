//! Exercise exactly the public pose implementation used by the desktop renderer.
use glam::{Mat4, Quat, Vec3, Vec4};
use native_client::{
    ground_particles::*,
    item_billboards::{Camera, Projection},
    item_emitters::{Group, Key},
    item_particles::{Lod, Node, Source, View, Visibility},
};
pub use native_client::{item_billboards, item_emitters, item_particles};
#[path = "../src/renderer/ground_particles/tests.rs"]
mod ground_particles;
