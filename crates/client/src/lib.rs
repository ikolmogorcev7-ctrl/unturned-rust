//! Shared renderer inputs for the desktop client and the synthetic Vulkan tests.
//! Link them once so local asset probes stay in the library test target.

#[path = "renderer/ground_particles.rs"]
pub mod ground_particles;
pub mod inspect_projection;
#[path = "renderer/item_billboards.rs"]
pub mod item_billboards;
#[path = "renderer/item_emitters.rs"]
pub mod item_emitters;
#[path = "renderer/item_particle_draw.rs"]
pub mod item_particle_draw;
#[path = "renderer/item_particle_stream.rs"]
pub mod item_particle_stream;
#[path = "character_capture/item_particles.rs"]
pub mod item_particles;
