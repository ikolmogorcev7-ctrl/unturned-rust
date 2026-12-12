//! Inline mip-zero source pixels. Public readers only; no row/color conversion.
use super::metadata::RawMetadata;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::io::Read;
use unity_rs_core::{
    loader::AssetCollection,
    serialized::SerializedFile,
    source::Region,
    texture::{RgbaImage, Texture2D, TextureFormat, TextureReadLimits, read_texture2d},
};

const MAX_OBJECT: u64 = 16 * 1024;
const MAX_OUTPUT: u64 = 4 * 1024 * 1024;

pub(super) struct Decoded {
    pub(super) image: RgbaImage,
    pub(super) report: PixelReport,
}
#[derive(Debug, Clone, Copy, Default, Serialize)]
pub(super) struct PixelCounters {
    texture_reader_calls: u32,
    decoder_calls: u32,
    raw_inline_hash_calls: u32,
    public_inline_hash_calls: u32,
    hashed_encoded_bytes: u64,
    mip_dimension_calls: u32,
    mip_region_calls: u32,
}
#[derive(Debug, Serialize)]
struct LimitsReport {
    maximum_dimension: u32,
    maximum_mip_levels: u32,
    maximum_image_count: u32,
    maximum_string_bytes: usize,
    maximum_platform_blob_bytes: usize,
    maximum_payload_bytes: u64,
    maximum_output_bytes: u64,
    maximum_decoder_working_bytes: u64,
}
impl From<TextureReadLimits> for LimitsReport {
    fn from(v: TextureReadLimits) -> Self {
        Self {
            maximum_dimension: v.maximum_dimension,
            maximum_mip_levels: v.maximum_mip_levels,
            maximum_image_count: v.maximum_image_count,
            maximum_string_bytes: v.maximum_string_bytes,
            maximum_platform_blob_bytes: v.maximum_platform_blob_bytes,
            maximum_payload_bytes: v.maximum_payload_bytes,
            maximum_output_bytes: v.maximum_output_bytes,
            maximum_decoder_working_bytes: v.maximum_decoder_working_bytes,
        }
    }
}
#[derive(Debug, Serialize)]
pub(super) struct MipReport {
    level: u32,
    width: u32,
    height: u32,
    data_offset: u64,
    encoded_bytes: u64,
}
#[derive(Debug, Serialize)]
pub(super) struct PixelReport {
    status: &'static str,
    scope: &'static str,
    row_order: &'static str,
    admitted_format_profile: &'static str,
    width: u32,
    height: u32,
    format_code: i32,
    image_count: u32,
    dimension: i32,
    complete_image_size: u32,
    mip_count: u32,
    mips_stripped: u32,
    name_bytes: usize,
    name_capacity_bytes: usize,
    encoded_bytes: u64,
    encoded_sha256: String,
    encoded_capacity: Option<u64>,
    encoded_capacity_status: &'static str,
    mip0_encoded_bytes: u64,
    mips: Vec<MipReport>,
    rgba_bytes: u64,
    rgba_capacity_bytes: u64,
    rgba_sha256: String,
    public_uses_unity_crunch_flag: bool,
    public_uses_unity_crunch_flag_scope: &'static str,
    limits: LimitsReport,
    counters: PixelCounters,
    requested_decoder_envelope: &'static str,
}
pub(super) fn limits() -> TextureReadLimits {
    TextureReadLimits {
        maximum_dimension: 1024,
        maximum_mip_levels: 11,
        maximum_image_count: 1,
        maximum_string_bytes: 1024,
        maximum_platform_blob_bytes: 4096,
        maximum_payload_bytes: 16 * 1024,
        maximum_output_bytes: MAX_OUTPUT,
        maximum_decoder_working_bytes: 16 * 1024 * 1024,
    }
}

// Fresh original metadata discovery measured RGBA32(code4). Exactly this format
// is admitted; public support for other codecs is not this source profile.
fn admitted_format(format: i32) -> bool {
    format == TextureFormat::RGBA32.0
}
struct Header {
    width: u32,
    height: u32,
    complete: u32,
    format: i32,
    mips: u32,
    stripped: u32,
    images: u32,
    dimension: i32,
    rgba_bytes: u64,
}
fn unsigned32(raw: &RawMetadata, path: &str) -> Result<u32, String> {
    u32::try_from(raw.unsigned(path)?).map_err(|_| format!("Raw {path} does not fitu32"))
}
fn nonnegative(raw: &RawMetadata, path: &str) -> Result<u32, String> {
    u32::try_from(raw.integer(path)?).map_err(|_| format!("Raw {path} is negative or exceedsu32"))
}
fn signed32(raw: &RawMetadata, path: &str) -> Result<i32, String> {
    i32::try_from(raw.integer(path)?).map_err(|_| format!("Raw {path} does not fiti32"))
}
fn header(raw: &RawMetadata, file: &SerializedFile, oi: usize) -> Result<Header, String> {
    let lim = limits();
    let object = file
        .objects
        .get(oi)
        .ok_or("Texture0 object index unavailable")?;
    if object.class_id != 28 || object.byte_size == 0 || object.byte_size > MAX_OBJECT {
        return Err(format!(
            "Texture0 class/object gate class={},bytes={},cap={MAX_OBJECT}",
            object.class_id, object.byte_size
        ));
    }
    if raw.target_platform != 19
        || file.target_platform != 19
        || file.header.version.0 != 22
        || file.header.endianness != 0
        || file.unity_version.full_version != "2022.3.62f3"
    {
        return Err("Texture0 requires declared Unity2022.3.62f3/22/LE/platform19".into());
    }
    if let Some(stream) = &raw.stream
        && (stream.offset != 0 || stream.size != 0 || !stream.path.is_empty())
    {
        return Err(format!(
            "ExternalPayloadNotAdmitted(path={:?},size={},offset={}); inline/nonempty stream conflict is also refused",
            stream.path, stream.size, stream.offset
        ));
    }
    if raw.has("m_StreamData") != raw.stream.is_some() {
        return Err("Stream descriptor presence is not established by raw metadata".into());
    }
    if raw.has("m_PlatformBlob") != raw.platform_blob.is_some() {
        return Err("Platform blob presence is not established by raw metadata".into());
    }
    if let Some(blob) = &raw.platform_blob
        && blob.size != 0
    {
        return Err(format!(
            "PlatformBlobNotAdmitted(size={}); required0",
            blob.size
        ));
    }
    if !matches!(raw.image.kind.as_str(), "TypelessData" | "ByteArray") {
        return Err(format!(
            "Unsupported inline image kind {:?}",
            raw.image.kind
        ));
    }
    if (raw.image.kind == "TypelessData") != raw.image.offset.is_some() {
        return Err("Inline image offset presence does not match public TypeValue kind".into());
    }
    if raw.image.size == 0 || raw.image.size > lim.maximum_payload_bytes {
        return Err(format!(
            "InlinePayloadNotAdmitted(size={},cap={})",
            raw.image.size, lim.maximum_payload_bytes
        ));
    }
    if raw.image.sha256.len() != 64
        || !raw
            .image
            .sha256
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err("Inline SHA256 evidence must be lowercase exact64hex".into());
    }
    let width = nonnegative(raw, "m_Width")?;
    let height = nonnegative(raw, "m_Height")?;
    if width == 0 || height == 0 || width > lim.maximum_dimension || height > lim.maximum_dimension
    {
        return Err(format!(
            "Texture0 positive dimensions required <= {}: {width}x{height}",
            lim.maximum_dimension
        ));
    }
    let rgba_bytes = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|n| n.checked_mul(4))
        .filter(|n| *n <= lim.maximum_output_bytes)
        .ok_or("Texture0 checkedRGBA shape exceeds4MiB before reader")?;
    usize::try_from(rgba_bytes).map_err(|_| "Texture0 RGBA request does not fitusize")?;
    let complete = unsigned32(raw, "m_CompleteImageSize")?;
    if u64::from(complete) != raw.image.size {
        return Err(format!(
            "Inline complete-image-size mismatch complete={complete},inline={}",
            raw.image.size
        ));
    }
    let format = signed32(raw, "m_TextureFormat")?;
    if !admitted_format(format) {
        return Err(format!(
            "UnsupportedExactFormat(code={format}); no fallback/alternate codec"
        ));
    }
    let mips = nonnegative(raw, "m_MipCount")?;
    // This is only a shape/count gate. Byte lengths below come from public APIs.
    let full_count = u32::BITS - width.max(height).leading_zeros();
    if mips == 0 || mips > lim.maximum_mip_levels || mips > full_count {
        return Err(format!(
            "InvalidMipCount(count={mips},full_chain={full_count},cap={})",
            lim.maximum_mip_levels
        ));
    }
    let stripped = nonnegative(raw, "m_MipsStripped")?;
    if stripped != 0 {
        return Err(format!("StrippedMipsNotAdmitted(count={stripped})"));
    }
    let images = nonnegative(raw, "m_ImageCount")?;
    let dimension = signed32(raw, "m_TextureDimension")?;
    if images != 1 || dimension != 2 {
        return Err(format!(
            "Single2DSurfaceRequired(image_count={images},dimension={dimension})"
        ));
    }
    Ok(Header {
        width,
        height,
        complete,
        format,
        mips,
        stripped,
        images,
        dimension,
        rgba_bytes,
    })
}
fn hash_region(region: &Region, counters: &mut PixelCounters) -> Result<String, String> {
    let mut hash = Sha256::new();
    let mut remaining = region.len();
    let mut cursor = region.cursor();
    let mut buffer = [0; 65536];
    while remaining != 0 {
        let count =
            usize::try_from(remaining.min(buffer.len() as u64)).map_err(|e| e.to_string())?;
        cursor
            .read_exact(&mut buffer[..count])
            .map_err(|e| e.to_string())?;
        hash.update(&buffer[..count]);
        remaining -= count as u64;
        counters.hashed_encoded_bytes = counters
            .hashed_encoded_bytes
            .checked_add(count as u64)
            .ok_or("Encoded hash counter overflow")?;
    }
    Ok(format!("{:x}", hash.finalize()))
}
fn crosscheck(
    texture: &Texture2D,
    h: &Header,
    raw: &RawMetadata,
    path_id: i64,
) -> Result<(), String> {
    if texture.path_id != path_id
        || texture.width != h.width
        || texture.height != h.height
        || texture.complete_image_size != h.complete
        || texture.format.0 != h.format
        || texture.mip_count != h.mips
        || texture.mips_stripped != h.stripped
        || texture.image_count != h.images
        || texture.dimension != h.dimension
        || texture.target_platform != raw.target_platform
    {
        return Err(format!(
            "Raw/public Texture2D header mismatch: public={}x{},format={},mips={},stripped={},images={},dimension={},complete={}",
            texture.width,
            texture.height,
            texture.format.0,
            texture.mip_count,
            texture.mips_stripped,
            texture.image_count,
            texture.dimension,
            texture.complete_image_size
        ));
    }
    if texture.platform_blob_size != 0
        || texture
            .platform_blob
            .as_ref()
            .is_some_and(|r| !r.is_empty())
    {
        return Err(format!(
            "Public platform blob not admitted: size={}",
            texture.platform_blob_size
        ));
    }
    if texture.data.len() != raw.image.size {
        return Err(format!(
            "Raw/public encoded length mismatch raw={},public={}",
            raw.image.size,
            texture.data.len()
        ));
    }
    Ok(())
}
fn validate_image(image: &RgbaImage, h: &Header) -> Result<(), String> {
    if image.width != h.width
        || image.height != h.height
        || image.pixels.len() as u64 != h.rgba_bytes
    {
        return Err(format!(
            "Decoded RGBA shape/length mismatch {}x{},len={},expected={}x{}/{}",
            image.width,
            image.height,
            image.pixels.len(),
            h.width,
            h.height,
            h.rgba_bytes
        ));
    }
    if image.pixels.len() as u64 > MAX_OUTPUT || image.pixels.capacity() as u64 > MAX_OUTPUT {
        return Err(format!(
            "Decoded RGBA retention length/capacity refusal len={},capacity={},cap={MAX_OUTPUT}; not a peak-allocation claim",
            image.pixels.len(),
            image.pixels.capacity()
        ));
    }
    Ok(())
}
pub(super) fn read(
    collection: &AssetCollection,
    file: &SerializedFile,
    oi: usize,
    raw: &RawMetadata,
) -> Result<Decoded, String> {
    read_with_hooks(collection, file, oi, raw, || {}, || {})
}
pub(super) fn read_with_hooks(
    collection: &AssetCollection,
    file: &SerializedFile,
    oi: usize,
    raw: &RawMetadata,
    mut before_texture: impl FnMut(),
    mut before_decode: impl FnMut(),
) -> Result<Decoded, String> {
    let mut counters = PixelCounters::default();
    let result = attempt(
        collection,
        file,
        oi,
        raw,
        &mut counters,
        &mut before_texture,
        &mut before_decode,
    );
    result.map_err(|reason| {
        let value = |p| raw.integer(p).map_or_else(|_| "Unknown".into(), |n| n.to_string());
        format!("Texture0 pixel refusal: width={},height={},format={},image_count={},dimension={},storage={},inline_bytes={},payload_cap={},RGBA_cap={MAX_OUTPUT},texture_calls={},decode_calls={},encoded_hashed_bytes={}: {reason}",
            value("m_Width"), value("m_Height"), value("m_TextureFormat"), value("m_ImageCount"), value("m_TextureDimension"),
            raw.image.kind, raw.image.size, limits().maximum_payload_bytes, counters.texture_reader_calls, counters.decoder_calls,
            counters.hashed_encoded_bytes)
    })
}
fn attempt(
    collection: &AssetCollection,
    file: &SerializedFile,
    oi: usize,
    raw: &RawMetadata,
    counters: &mut PixelCounters,
    before_texture: &mut impl FnMut(),
    before_decode: &mut impl FnMut(),
) -> Result<Decoded, String> {
    let h = header(raw, file, oi)?;
    let object = file.object_region(oi).map_err(|e| e.to_string())?;
    let raw_region = if let Some(offset) = raw.image.offset {
        let region = object
            .subregion(offset, raw.image.size)
            .map_err(|e| e.to_string())?;
        counters.raw_inline_hash_calls += 1;
        let actual = hash_region(&region, counters)?;
        if actual != raw.image.sha256 {
            return Err(format!(
                "Raw inline Region SHA mismatch expected={},actual={actual}",
                raw.image.sha256
            ));
        }
        Some(region)
    } else {
        None
    };
    counters.texture_reader_calls += 1;
    before_texture();
    let texture = read_texture2d(collection, file, oi, limits()).map_err(|e| e.to_string())?;
    crosscheck(&texture, &h, raw, file.objects[oi].path_id)?;
    if let Some(region) = raw_region
        && region != texture.data
    {
        return Err(
            "Public inline Region differs from exact same-source object-relative TypeValue range"
                .into(),
        );
    }
    counters.public_inline_hash_calls += 1;
    let encoded_sha256 = hash_region(&texture.data, counters)?;
    if encoded_sha256 != raw.image.sha256 {
        return Err(format!(
            "Public inline SHA mismatch raw={},public={encoded_sha256}",
            raw.image.sha256
        ));
    }
    let mut total = 0_u64;
    let mut mips = Vec::new();
    mips.try_reserve_exact(h.mips as usize)
        .map_err(|e| e.to_string())?;
    for level in 0..h.mips {
        counters.mip_dimension_calls += 1;
        let (width, height) = texture.mip_dimensions(level).map_err(|e| e.to_string())?;
        counters.mip_region_calls += 1;
        let region = texture.mip_region(level).map_err(|e| e.to_string())?;
        let end = total
            .checked_add(region.len())
            .filter(|n| *n <= limits().maximum_payload_bytes)
            .ok_or("Mip chain checked sum exceeds payload cap")?;
        let expected = texture
            .data
            .subregion(total, region.len())
            .map_err(|e| e.to_string())?;
        if expected != region {
            return Err(format!("Noncontiguous public mip Region at level{level}"));
        }
        mips.push(MipReport {
            level,
            width,
            height,
            data_offset: total,
            encoded_bytes: region.len(),
        });
        total = end;
    }
    if total != texture.data.len() || total != u64::from(texture.complete_image_size) {
        return Err(format!(
            "Mip chain size mismatch public_sum={total},data={},complete={}",
            texture.data.len(),
            texture.complete_image_size
        ));
    }
    counters.decoder_calls += 1;
    before_decode();
    let image = texture
        .decode_mip_rgba8(0, limits())
        .map_err(|e| e.to_string())?;
    validate_image(&image, &h)?;
    let rgba_sha256 = format!("{:x}", Sha256::digest(&image.pixels));
    let report = PixelReport {
        status: "DecodedInlineMip0SourceOnly",
        scope: "No runtime appearance, sampler/color-space/defaults, source/native/cache proof or frame equivalence",
        row_order: "Tightly packed RGBA8 rows in Unity decoded row order; no vertical flip",
        admitted_format_profile: "RGBA32(code4) only; independently measured original source format",
        width: h.width,
        height: h.height,
        format_code: h.format,
        image_count: h.images,
        dimension: h.dimension,
        complete_image_size: h.complete,
        mip_count: h.mips,
        mips_stripped: h.stripped,
        name_bytes: texture.name.len(),
        name_capacity_bytes: texture.name.capacity(),
        encoded_bytes: texture.data.len(),
        encoded_sha256,
        encoded_capacity: None,
        encoded_capacity_status: "UnavailableInPublicApi; encoded length/request only, not allocator peak",
        mip0_encoded_bytes: mips[0].encoded_bytes,
        mips,
        rgba_bytes: image.pixels.len() as u64,
        rgba_capacity_bytes: image.pixels.capacity() as u64,
        rgba_sha256,
        public_uses_unity_crunch_flag: texture.uses_unity_crunch,
        public_uses_unity_crunch_flag_scope: "Public flag is version-wide on2022; exact admitted format controls codec selection",
        limits: limits().into(),
        counters: *counters,
        requested_decoder_envelope: "Encoded request<=16KiB + RGBA request<=4MiB + bounded metadata; working limit16MiB is not a global RSS/allocator-peak bound",
    };
    Ok(Decoded { image, report })
}

#[cfg(test)]
#[path = "pixel_tests.rs"]
mod tests;
