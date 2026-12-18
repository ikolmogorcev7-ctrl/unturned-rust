//! Shared rigid geometry used by clothing, held tools and dropped items.
use serde::Deserialize;

#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Attachment {
    pub vertices: Vec<[f32; 3]>,
    #[serde(default)]
    pub colors: Vec<[u8; 4]>,
    #[serde(default)]
    pub uv: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}
