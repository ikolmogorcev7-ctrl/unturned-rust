//! Handwritten Unity2022 serialized22 class28 + embedded tree source writers.
//! No original bytes, public Texture2D mutation, or replacement production reader.
use std::collections::BTreeMap;
use unity_rs_core::{
    loader::{AssetCollection, LoadedSerializedFile},
    serialized::SerializedFile,
    source::Region,
};

#[derive(Clone)]
pub(super) struct Node {
    pub ty: String,
    pub name: String,
    pub level: u8,
    pub size: i32,
    pub flags: i32,
}
impl Node {
    pub fn new(ty: &str, name: &str, level: u8, size: i32) -> Self {
        Self {
            ty: ty.into(),
            name: name.into(),
            level,
            size,
            flags: 0,
        }
    }
}

pub(super) struct Spec {
    pub width: i32,
    pub height: i32,
    pub complete_size: u32,
    pub stripped: i32,
    pub format: i32,
    pub mips: i32,
    pub image_count: i32,
    pub dimension: i32,
    pub readable: u8,
    pub preprocessed: u8,
    pub ignore_mip_limit: u8,
    pub alpha_optional: u8,
    pub streaming: u8,
    pub mip_bias_bits: u32,
    pub blob: Vec<u8>,
    pub image: Vec<u8>,
    pub stream_offset: u64,
    pub stream_size: u32,
    pub stream_path: String,
}
impl Default for Spec {
    fn default() -> Self {
        Self {
            width: 2,
            height: 2,
            complete_size: 16,
            stripped: 0,
            format: 4,
            mips: 1,
            image_count: 1,
            dimension: 2,
            readable: 0,
            preprocessed: 0,
            ignore_mip_limit: 0,
            alpha_optional: 0,
            streaming: 0,
            mip_bias_bits: 0,
            blob: Vec::new(),
            // Deliberately unequal channels/alpha and different source rows.
            image: vec![
                1, 2, 3, 4, 10, 20, 30, 40, 50, 60, 70, 80, 90, 100, 110, 120,
            ],
            stream_offset: 0,
            stream_size: 0,
            stream_path: String::new(),
        }
    }
}

pub(super) struct Fixture {
    pub nodes: Vec<Node>,
    pub payload: Vec<u8>,
    pub offsets: BTreeMap<&'static str, usize>,
    pub class_id: i32,
    pub embedded_tree: bool,
    pub extra_tree_string_bytes: usize,
}
impl Fixture {
    pub fn file(&self) -> SerializedFile {
        SerializedFile::open(Region::from_bytes(self.bytes())).unwrap()
    }
    pub fn bytes(&self) -> Vec<u8> {
        serialized(
            &self.nodes,
            &self.payload,
            self.class_id,
            self.embedded_tree,
            self.extra_tree_string_bytes,
        )
    }
    pub fn node_mut(&mut self, field: &str) -> &mut Node {
        self.nodes
            .iter_mut()
            .find(|node| node.name == field)
            .unwrap()
    }
}

pub(super) fn fixture(spec: &Spec) -> Fixture {
    let mut writer = Writer {
        nodes: vec![Node::new("Texture2D", "Base", 0, -1)],
        payload: Vec::new(),
        offsets: BTreeMap::new(),
    };
    writer.string("m_Name", "synthetic texture", 1);
    writer.scalar(
        "int",
        "m_ForcedFallbackFormat",
        0_i32.to_le_bytes().as_slice(),
    );
    writer.boolean("m_DownscaleFallback", 0, false);
    writer.boolean("m_IsAlphaChannelOptional", spec.alpha_optional, true);
    writer.scalar("int", "m_Width", &spec.width.to_le_bytes());
    writer.scalar("int", "m_Height", &spec.height.to_le_bytes());
    writer.scalar(
        "unsigned int",
        "m_CompleteImageSize",
        &spec.complete_size.to_le_bytes(),
    );
    writer.scalar("int", "m_MipsStripped", &spec.stripped.to_le_bytes());
    writer.scalar("int", "m_TextureFormat", &spec.format.to_le_bytes());
    writer.scalar("int", "m_MipCount", &spec.mips.to_le_bytes());
    writer.boolean("m_IsReadable", spec.readable, false);
    writer.boolean("m_IsPreProcessed", spec.preprocessed, false);
    writer.boolean("m_IgnoreMipmapLimit", spec.ignore_mip_limit, true);
    writer.string("m_MipmapLimitGroupName", "", 1);
    writer.boolean("m_StreamingMipmaps", spec.streaming, true);
    writer.scalar("int", "m_StreamingMipmapsPriority", &(-7_i32).to_le_bytes());
    writer.scalar("int", "m_ImageCount", &spec.image_count.to_le_bytes());
    writer.scalar("int", "m_TextureDimension", &spec.dimension.to_le_bytes());
    writer
        .nodes
        .push(Node::new("GLTextureSettings", "m_TextureSettings", 1, 24));
    for (name, value) in [
        ("m_FilterMode", 2_i32),
        ("m_Aniso", 4),
        ("m_WrapU", 1),
        ("m_WrapV", 2),
        ("m_WrapW", 3),
    ] {
        if name == "m_WrapU" {
            writer.nested_scalar(
                "float",
                "m_MipBias",
                "m_TextureSettings.m_MipBias",
                &spec.mip_bias_bits.to_le_bytes(),
            );
        }
        let path = match name {
            "m_FilterMode" => "m_TextureSettings.m_FilterMode",
            "m_Aniso" => "m_TextureSettings.m_Aniso",
            "m_WrapU" => "m_TextureSettings.m_WrapU",
            "m_WrapV" => "m_TextureSettings.m_WrapV",
            _ => "m_TextureSettings.m_WrapW",
        };
        writer.nested_scalar("int", name, path, &value.to_le_bytes());
    }
    writer.scalar("int", "m_LightmapFormat", &(-2_i32).to_le_bytes());
    writer.scalar("int", "m_ColorSpace", &(17_i32).to_le_bytes());
    writer
        .nodes
        .push(Node::new("vector", "m_PlatformBlob", 1, -1));
    let mut array = Node::new("Array", "Array", 2, -1);
    array.flags = 0x4000;
    writer.nodes.push(array);
    writer.nodes.push(Node::new("int", "size", 3, 4));
    writer.nodes.push(Node::new("UInt8", "data", 3, 1));
    writer
        .offsets
        .insert("m_PlatformBlob", writer.payload.len());
    writer
        .payload
        .extend_from_slice(&(spec.blob.len() as i32).to_le_bytes());
    writer.payload.extend_from_slice(&spec.blob);
    align(&mut writer.payload, 4);
    let mut image = Node::new("TypelessData", "image data", 1, -1);
    image.flags = 0x4000;
    writer.nodes.push(image);
    writer.nodes.push(Node::new("int", "size", 2, 4));
    writer.nodes.push(Node::new("UInt8", "data", 2, 1));
    writer.offsets.insert("image data", writer.payload.len());
    writer
        .payload
        .extend_from_slice(&(spec.image.len() as i32).to_le_bytes());
    writer.offsets.insert("image bytes", writer.payload.len());
    writer.payload.extend_from_slice(&spec.image);
    align(&mut writer.payload, 4);
    writer
        .nodes
        .push(Node::new("StreamingInfo", "m_StreamData", 1, -1));
    writer.nested_scalar(
        "UInt64",
        "offset",
        "m_StreamData.offset",
        &spec.stream_offset.to_le_bytes(),
    );
    writer.nested_scalar(
        "unsigned int",
        "size",
        "m_StreamData.size",
        &spec.stream_size.to_le_bytes(),
    );
    writer.string("path", &spec.stream_path, 2);
    Fixture {
        nodes: writer.nodes,
        payload: writer.payload,
        offsets: writer.offsets,
        class_id: 28,
        embedded_tree: true,
        extra_tree_string_bytes: 0,
    }
}

struct Writer {
    nodes: Vec<Node>,
    payload: Vec<u8>,
    offsets: BTreeMap<&'static str, usize>,
}
impl Writer {
    fn scalar(&mut self, ty: &str, field: &'static str, bytes: &[u8]) {
        self.nodes.push(Node::new(ty, field, 1, bytes.len() as i32));
        self.offsets.insert(field, self.payload.len());
        self.payload.extend_from_slice(bytes);
    }
    fn nested_scalar(&mut self, ty: &str, field: &str, path: &'static str, bytes: &[u8]) {
        self.nodes.push(Node::new(ty, field, 2, bytes.len() as i32));
        self.offsets.insert(path, self.payload.len());
        self.payload.extend_from_slice(bytes);
    }
    fn boolean(&mut self, field: &'static str, byte: u8, aligned: bool) {
        self.scalar("bool", field, &[byte]);
        if aligned {
            self.nodes.last_mut().unwrap().flags = 0x4000;
            align(&mut self.payload, 4);
        }
    }
    fn string(&mut self, field: &'static str, value: &str, level: u8) {
        self.nodes.push(Node::new("string", field, level, -1));
        let mut array = Node::new("Array", "Array", level + 1, -1);
        array.flags = 0x4000;
        self.nodes.push(array);
        self.nodes.push(Node::new("int", "size", level + 2, 4));
        self.nodes.push(Node::new("char", "data", level + 2, 1));
        self.offsets.insert(field, self.payload.len());
        self.payload
            .extend_from_slice(&(value.len() as i32).to_le_bytes());
        self.payload.extend_from_slice(value.as_bytes());
        align(&mut self.payload, 4);
    }
}

pub(super) fn collection(file: SerializedFile) -> AssetCollection {
    AssetCollection::from_loaded_parts(
        vec![LoadedSerializedFile {
            path: "synthetic.assets".into(),
            file,
        }],
        vec![],
    )
}

fn serialized(
    nodes: &[Node],
    payload: &[u8],
    class_id: i32,
    embedded_tree: bool,
    extra_tree_string_bytes: usize,
) -> Vec<u8> {
    let mut strings = Vec::new();
    let mut encoded_nodes = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        let type_offset = strings.len() as u32;
        strings.extend_from_slice(node.ty.as_bytes());
        strings.push(0);
        let name_offset = strings.len() as u32;
        strings.extend_from_slice(node.name.as_bytes());
        strings.push(0);
        encoded_nodes.extend_from_slice(&1_u16.to_le_bytes());
        encoded_nodes.extend_from_slice(&[node.level, 0]);
        encoded_nodes.extend_from_slice(&type_offset.to_le_bytes());
        encoded_nodes.extend_from_slice(&name_offset.to_le_bytes());
        encoded_nodes.extend_from_slice(&node.size.to_le_bytes());
        encoded_nodes.extend_from_slice(&(index as i32).to_le_bytes());
        encoded_nodes.extend_from_slice(&node.flags.to_le_bytes());
        encoded_nodes.extend_from_slice(&0_u64.to_le_bytes());
    }
    strings.resize(
        strings.len().checked_add(extra_tree_string_bytes).unwrap(),
        0,
    );
    let mut metadata = b"2022.3.62f3\0".to_vec();
    metadata.extend_from_slice(&19_i32.to_le_bytes());
    metadata.push(u8::from(embedded_tree));
    metadata.extend_from_slice(&1_i32.to_le_bytes()); // one native type
    metadata.extend_from_slice(&class_id.to_le_bytes());
    metadata.push(0);
    metadata.extend_from_slice(&(-1_i16).to_le_bytes());
    metadata.extend_from_slice(&[class_id as u8; 16]); // synthetic opaque type hash
    if embedded_tree {
        metadata.extend_from_slice(&(nodes.len() as i32).to_le_bytes());
        metadata.extend_from_slice(&(strings.len() as i32).to_le_bytes());
        metadata.extend_from_slice(&encoded_nodes);
        metadata.extend_from_slice(&strings);
        metadata.extend_from_slice(&0_i32.to_le_bytes()); // type dependencies
    }
    metadata.extend_from_slice(&1_i32.to_le_bytes()); // one object
    align(&mut metadata, 4);
    metadata.extend_from_slice(&(-501_i64).to_le_bytes());
    metadata.extend_from_slice(&0_i64.to_le_bytes());
    metadata.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    metadata.extend_from_slice(&0_i32.to_le_bytes()); // type0
    metadata.extend_from_slice(&0_i32.to_le_bytes()); // script types
    metadata.extend_from_slice(&0_i32.to_le_bytes()); // externals
    metadata.extend_from_slice(&0_i32.to_le_bytes()); // reference types
    metadata.push(0); // user info
    let start = (48 + metadata.len()).div_ceil(16) * 16;
    let end = start + payload.len();
    let mut out = vec![0; 48];
    out[8..12].copy_from_slice(&22_u32.to_be_bytes());
    out[20..24].copy_from_slice(&(metadata.len() as u32).to_be_bytes());
    out[24..32].copy_from_slice(&(end as i64).to_be_bytes());
    out[32..40].copy_from_slice(&(start as i64).to_be_bytes());
    out.extend_from_slice(&metadata);
    out.resize(start, 0);
    out.extend_from_slice(payload);
    out
}
fn align(bytes: &mut Vec<u8>, alignment: usize) {
    bytes.resize(bytes.len().div_ceil(alignment) * alignment, 0);
}
