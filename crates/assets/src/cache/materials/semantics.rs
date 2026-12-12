//! Untrusted authored inputs and explicitly evidenced shader/pass interpretations.
//! Validation is structural: evidence and shader identities are caller assertions,
//! never proof of source bytes or shader parity. No Unity state is inferred here.

use super::{MaterialResult, SourceObjectId, TextureBinding, no_controls, require};
use serde::{
    Deserialize, Serialize,
    de::{IgnoredAny, SeqAccess, Visitor},
};
use std::{collections::BTreeSet, fmt, marker::PhantomData};

pub const MAX_PROPERTIES: usize = 256;
pub const MAX_PASSES: usize = 64;
pub const MAX_STATES: usize = 128;

fn bounded_vec<'de, D, T, const MAX: usize>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Bounded<T, const MAX: usize>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const MAX: usize> Visitor<'de> for Bounded<T, MAX> {
        type Value = Vec<T>;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "an array with at most {MAX} items")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Vec<T>, A::Error> {
            if seq.size_hint().is_some_and(|len| len > MAX) {
                return Err(serde::de::Error::custom(
                    "material array exceeds item budget",
                ));
            }
            let mut values = Vec::with_capacity(seq.size_hint().unwrap_or(0).min(MAX));
            while values.len() < MAX {
                match seq.next_element()? {
                    Some(value) => values.push(value),
                    None => return Ok(values),
                }
            }
            if seq.next_element::<IgnoredAny>()?.is_some() {
                return Err(serde::de::Error::custom(
                    "material array exceeds item budget",
                ));
            }
            Ok(values)
        }
    }
    deserializer.deserialize_seq(Bounded::<T, MAX>(PhantomData))
}

fn text(value: &str, max: usize, message: &str) -> MaterialResult<()> {
    require(
        !value.trim().is_empty() && value.len() <= max && no_controls(value),
        message,
    )
}
fn finite(value: f32) -> MaterialResult<()> {
    require(value.is_finite(), "material value must be finite")
}
fn zero(value: &mut f32) {
    if *value == 0.0 {
        *value = 0.0;
    }
}

/// A locator within exact source-container identity; not verified by this module.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub source: SourceObjectId,
    pub locator: String,
}
impl Evidence {
    pub fn validate(&self) -> MaterialResult<()> {
        text(
            &self.locator,
            1024,
            "evidence locator must be 1..1024 bytes without controls",
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Resolution<T> {
    Pending { reason: String },
    Resolved { value: T, evidence: Evidence },
}
impl<T> Resolution<T> {
    pub fn validate_with(
        &self,
        validate: impl FnOnce(&T) -> MaterialResult<()>,
    ) -> MaterialResult<()> {
        match self {
            Self::Pending { reason } => text(
                reason,
                1024,
                "pending reason must be 1..1024 bytes without controls",
            ),
            Self::Resolved { value, evidence } => {
                evidence.validate()?;
                validate(value)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ShaderRef {
    Null {},
    Resolved {
        key: SourceObjectId,
    },
    Pending {
        requested: Option<SourceObjectId>,
        reason: String,
    },
}
impl ShaderRef {
    pub fn resolved_key(&self) -> Option<&SourceObjectId> {
        match self {
            Self::Resolved { key } => Some(key),
            _ => None,
        }
    }
    pub fn validate(&self) -> MaterialResult<()> {
        if let Self::Pending { reason, .. } = self {
            text(
                reason,
                1024,
                "pending shader reason must be 1..1024 bytes without controls",
            )?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Workflow {
    StandardMetallic,
    StandardSpecular,
    SyntheticOpaqueUnlit,
    /// Explicit native diffuse calibration; does not identify a source BRDF.
    SyntheticLambert,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum TemplateSelection {
    Pending {
        reason: String,
    },
    Confirmed {
        shader: SourceObjectId,
        template_id: String,
        version: String,
        workflow: Workflow,
        evidence: Box<Evidence>,
    },
}
impl TemplateSelection {
    fn validate(&self, shader_ref: &ShaderRef) -> MaterialResult<()> {
        match self {
            Self::Pending { reason } => text(
                reason,
                1024,
                "pending template reason must be nonblank and bounded",
            ),
            Self::Confirmed {
                shader,
                template_id,
                version,
                evidence,
                ..
            } => {
                require(
                    shader_ref.resolved_key() == Some(shader),
                    "confirmed template must match resolved shader identity",
                )?;
                text(
                    template_id,
                    256,
                    "template id must be 1..256 bytes without controls",
                )?;
                text(
                    version,
                    256,
                    "template version must be 1..256 bytes without controls",
                )?;
                evidence.validate()
            }
        }
    }
}

/// Metadata annotation, not an instruction to convert saved scalar/color values.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueEncoding {
    Unknown,
    SourceGammaAnnotated,
    Linear,
    Srgb,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum PropertyValue {
    Scalar {
        value: f32,
        encoding: ValueEncoding,
    },
    Color {
        rgba: [f32; 4],
        encoding: ValueEncoding,
    },
}
impl PropertyValue {
    fn validate(&self) -> MaterialResult<()> {
        match self {
            Self::Scalar { value, .. } => finite(*value),
            Self::Color { rgba, .. } => rgba.iter().try_for_each(|v| finite(*v)),
        }
    }
    fn normalize(&mut self) {
        match self {
            Self::Scalar { value, .. } => zero(value),
            Self::Color { rgba, .. } => rgba.iter_mut().for_each(zero),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialProperty {
    pub source_slot: u32,
    pub property: String,
    pub value: PropertyValue,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tag {
    pub source_slot: u32,
    pub key: String,
    pub value: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StateField {
    Cull,
    FrontFace,
    DepthCompare,
    DepthWrite,
    DepthClip,
    BlendSourceRgb,
    BlendDestinationRgb,
    BlendOperationRgb,
    BlendSourceAlpha,
    BlendDestinationAlpha,
    BlendOperationAlpha,
    ColorMask,
    AlphaToCoverage,
    AlphaClip,
    AlphaCutoff,
    OffsetFactor,
    OffsetUnits,
    OffsetClamp,
    StencilReference,
    StencilReadMask,
    StencilWriteMask,
    StencilCompareFront,
    StencilPassFront,
    StencilFailFront,
    StencilDepthFailFront,
    StencilCompareBack,
    StencilPassBack,
    StencilFailBack,
    StencilDepthFailBack,
}
impl StateField {
    fn targeted(self) -> bool {
        matches!(
            self,
            Self::BlendSourceRgb
                | Self::BlendDestinationRgb
                | Self::BlendOperationRgb
                | Self::BlendSourceAlpha
                | Self::BlendDestinationAlpha
                | Self::BlendOperationAlpha
                | Self::ColorMask
        )
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StateExpression {
    NotDeclared {},
    Fixed {
        value: f32,
        evidence: Evidence,
    },
    /// raw_value preserves serialized metadata; it is never a fallback value.
    Property {
        property: String,
        raw_value: f32,
        evidence: Evidence,
    },
    Unknown {
        raw_name: String,
        raw_value: Option<f32>,
        reason: String,
        evidence: Option<Evidence>,
    },
}
impl StateExpression {
    fn validate(&self) -> MaterialResult<()> {
        match self {
            Self::NotDeclared {} => Ok(()),
            Self::Fixed { value, evidence } => {
                finite(*value)?;
                evidence.validate()
            }
            Self::Property {
                property,
                raw_value,
                evidence,
            } => {
                text(
                    property,
                    256,
                    "state property must be 1..256 bytes without controls",
                )?;
                finite(*raw_value)?;
                evidence.validate()
            }
            Self::Unknown {
                raw_name,
                raw_value,
                reason,
                evidence,
            } => {
                require(
                    raw_name.len() <= 256 && no_controls(raw_name),
                    "unknown state name is oversized or contains controls",
                )?;
                if let Some(value) = raw_value {
                    finite(*value)?;
                }
                text(
                    reason,
                    1024,
                    "unknown state reason must be nonblank and bounded",
                )?;
                if let Some(value) = evidence {
                    value.validate()?;
                }
                Ok(())
            }
        }
    }
    fn normalize(&mut self) {
        match self {
            Self::Fixed { value, .. } => zero(value),
            Self::Property { raw_value, .. } => zero(raw_value),
            Self::Unknown {
                raw_value: Some(value),
                ..
            } => zero(value),
            _ => {}
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RawState {
    pub field: StateField,
    /// Blend/color-mask state explicitly selects an MRT index; other fields use None.
    pub target: Option<u8>,
    pub expression: StateExpression,
}

macro_rules! state_enum {
    ($name:ident { $($variant:ident),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($variant),+ }
    };
}
state_enum!(CullMode { None, Front, Back });
state_enum!(FrontFace {
    Clockwise,
    CounterClockwise
});
state_enum!(CompareOp {
    Never,
    Less,
    Equal,
    LessOrEqual,
    Greater,
    NotEqual,
    GreaterOrEqual,
    Always
});
state_enum!(BlendFactor {
    Zero,
    One,
    SourceColor,
    OneMinusSourceColor,
    DestinationColor,
    OneMinusDestinationColor,
    SourceAlpha,
    OneMinusSourceAlpha,
    DestinationAlpha,
    OneMinusDestinationAlpha,
    ConstantColor,
    OneMinusConstantColor,
    ConstantAlpha,
    OneMinusConstantAlpha,
    SourceAlphaSaturate
});
state_enum!(BlendOp {
    Add,
    Subtract,
    ReverseSubtract,
    Min,
    Max
});
state_enum!(StencilOp {
    Keep,
    Zero,
    Replace,
    IncrementClamp,
    DecrementClamp,
    Invert,
    IncrementWrap,
    DecrementWrap
});

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AlphaClip {
    Disabled {},
    Threshold { value: f32 },
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DepthBias {
    pub constant: f32,
    pub slope: f32,
    pub clamp: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StencilFace {
    pub compare: CompareOp,
    pub pass: StencilOp,
    pub fail: StencilOp,
    pub depth_fail: StencilOp,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StencilState {
    pub enabled: bool,
    pub front: StencilFace,
    pub back: StencilFace,
    pub reference: u32,
    pub read_mask: u32,
    pub write_mask: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlendTarget {
    pub target: u8,
    pub enabled: Resolution<bool>,
    pub source_rgb: Resolution<BlendFactor>,
    pub destination_rgb: Resolution<BlendFactor>,
    pub operation_rgb: Resolution<BlendOp>,
    pub source_alpha: Resolution<BlendFactor>,
    pub destination_alpha: Resolution<BlendFactor>,
    pub operation_alpha: Resolution<BlendOp>,
    /// Backend-neutral bits R=1, G=2, B=4, A=8; not Unity enum integers.
    pub color_mask: Resolution<u8>,
}
impl BlendTarget {
    fn validate(&self) -> MaterialResult<()> {
        require(self.target < 8, "blend target must be 0..7")?;
        self.enabled.validate_with(|_| Ok(()))?;
        self.source_rgb.validate_with(|_| Ok(()))?;
        self.destination_rgb.validate_with(|_| Ok(()))?;
        self.operation_rgb.validate_with(|_| Ok(()))?;
        self.source_alpha.validate_with(|_| Ok(()))?;
        self.destination_alpha.validate_with(|_| Ok(()))?;
        self.operation_alpha.validate_with(|_| Ok(()))?;
        self.color_mask
            .validate_with(|v| require(*v <= 15, "color write mask must be four bits"))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectiveRenderState {
    pub cull: Resolution<CullMode>,
    pub front_face: Resolution<FrontFace>,
    pub depth_compare: Resolution<CompareOp>,
    pub depth_write: Resolution<bool>,
    pub depth_clip: Resolution<bool>,
    #[serde(deserialize_with = "bounded_vec::<_, _, 8>")]
    pub blend_targets: Vec<BlendTarget>,
    pub blend_constants: Resolution<[f32; 4]>,
    pub alpha_to_coverage: Resolution<bool>,
    pub alpha_clip: Resolution<AlphaClip>,
    pub depth_bias: Resolution<DepthBias>,
    pub stencil: Resolution<StencilState>,
}
impl EffectiveRenderState {
    fn validate(&self) -> MaterialResult<()> {
        self.cull.validate_with(|_| Ok(()))?;
        self.front_face.validate_with(|_| Ok(()))?;
        self.depth_compare.validate_with(|_| Ok(()))?;
        self.depth_write.validate_with(|_| Ok(()))?;
        self.depth_clip.validate_with(|_| Ok(()))?;
        self.blend_constants
            .validate_with(|values| values.iter().try_for_each(|v| finite(*v)))?;
        self.alpha_to_coverage.validate_with(|_| Ok(()))?;
        self.alpha_clip.validate_with(|v| match v {
            AlphaClip::Disabled {} => Ok(()),
            AlphaClip::Threshold { value } => finite(*value),
        })?;
        self.depth_bias.validate_with(|v| {
            finite(v.constant)?;
            finite(v.slope)?;
            finite(v.clamp)
        })?;
        self.stencil.validate_with(|_| Ok(()))?;
        require(
            !self.blend_targets.is_empty() && self.blend_targets.len() <= 8,
            "effective state must explicitly describe 1..8 blend targets",
        )?;
        let mut targets = BTreeSet::new();
        for target in &self.blend_targets {
            require(targets.insert(target.target), "duplicate blend target")?;
            target.validate()?;
        }
        Ok(())
    }
    fn normalize(&mut self) {
        self.blend_targets
            .sort_unstable_by_key(|target| target.target);
        if let Resolution::Resolved { value, .. } = &mut self.blend_constants {
            value.iter_mut().for_each(zero);
        }
        if let Resolution::Resolved {
            value: AlphaClip::Threshold { value },
            ..
        } = &mut self.alpha_clip
        {
            zero(value);
        }
        if let Resolution::Resolved { value, .. } = &mut self.depth_bias {
            zero(&mut value.constant);
            zero(&mut value.slope);
            zero(&mut value.clamp);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PassInput {
    pub subshader: u16,
    pub pass: u16,
    pub variant: String,
    pub lod: Option<u32>,
    pub name: String,
    pub light_mode: Option<String>,
    #[serde(deserialize_with = "bounded_vec::<_, _, 256>")]
    pub keywords: Vec<String>,
    #[serde(deserialize_with = "bounded_vec::<_, _, MAX_STATES>")]
    pub raw_states: Vec<RawState>,
    pub effective: EffectiveRenderState,
}
impl PassInput {
    fn validate(&self) -> MaterialResult<()> {
        text(
            &self.variant,
            256,
            "pass variant must be nonblank and bounded",
        )?;
        require(
            self.name.len() <= 256 && no_controls(&self.name),
            "pass name must be bounded and without controls",
        )?;
        if let Some(mode) = &self.light_mode {
            text(mode, 256, "LightMode must be nonblank and bounded")?;
        }
        unique_strings(&self.keywords, "invalid pass keywords")?;
        require(
            self.raw_states.len() <= MAX_STATES,
            "pass exceeds raw-state budget",
        )?;
        let mut fields = BTreeSet::new();
        for state in &self.raw_states {
            require(
                fields.insert((state.field, state.target)),
                "duplicate raw state field/target",
            )?;
            require(
                state.field.targeted() == state.target.is_some()
                    && state.target.is_none_or(|v| v < 8),
                "raw state target must match field and be 0..7",
            )?;
            state.expression.validate()?;
        }
        self.effective.validate()
    }
}

fn unique_strings(values: &[String], message: &str) -> MaterialResult<()> {
    require(values.len() <= 256, message)?;
    let mut seen = BTreeSet::new();
    for value in values {
        text(value, 256, message)?;
        require(seen.insert(value), message)?;
    }
    Ok(())
}

/// Public fields are untrusted authoring inputs. Only the enclosing validated
/// scene grants a usable contract; direct Deserialize does not validate this type.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaterialInput {
    pub source_material: SourceObjectId,
    pub shader: ShaderRef,
    pub template: TemplateSelection,
    #[serde(deserialize_with = "bounded_vec::<_, _, MAX_PROPERTIES>")]
    pub properties: Vec<MaterialProperty>,
    #[serde(deserialize_with = "bounded_vec::<_, _, 256>")]
    pub bindings: Vec<TextureBinding>,
    #[serde(deserialize_with = "bounded_vec::<_, _, 256>")]
    pub keywords: Vec<String>,
    #[serde(deserialize_with = "bounded_vec::<_, _, 256>")]
    pub tags: Vec<Tag>,
    /// Saved raw queue, including -1. Effective queue selection is not inferred.
    pub render_queue: i32,
    #[serde(deserialize_with = "bounded_vec::<_, _, 256>")]
    pub disabled_passes: Vec<String>,
    #[serde(deserialize_with = "bounded_vec::<_, _, MAX_PASSES>")]
    pub passes: Vec<PassInput>,
}
impl MaterialInput {
    pub fn validate(&self) -> MaterialResult<()> {
        self.shader.validate()?;
        self.template.validate(&self.shader)?;
        require(
            self.properties.len() <= MAX_PROPERTIES,
            "material exceeds property budget",
        )?;
        require(
            self.bindings.len() <= super::MAX_BINDINGS,
            "material exceeds binding budget",
        )?;
        require(self.tags.len() <= 256, "material exceeds tag budget")?;
        require(
            self.passes.len() <= MAX_PASSES,
            "material exceeds pass budget",
        )?;
        unique_strings(&self.keywords, "invalid material keywords")?;
        unique_strings(&self.disabled_passes, "invalid disabled-pass names")?;
        let mut slots = BTreeSet::new();
        for property in &self.properties {
            require(
                property.source_slot <= 65535 && slots.insert(property.source_slot),
                "duplicate/invalid property source_slot",
            )?;
            text(
                &property.property,
                256,
                "property name must be nonblank and bounded",
            )?;
            property.value.validate()?;
        }
        slots.clear();
        for binding in &self.bindings {
            require(
                slots.insert(binding.source_slot()),
                "duplicate binding source_slot",
            )?;
            binding.texture().validate()?;
        }
        slots.clear();
        for tag in &self.tags {
            require(
                tag.source_slot <= 65535 && slots.insert(tag.source_slot),
                "duplicate/invalid tag source_slot",
            )?;
            text(&tag.key, 256, "tag key must be nonblank and bounded")?;
            require(
                tag.value.len() <= 1024 && no_controls(&tag.value),
                "tag value is oversized or contains controls",
            )?;
        }
        let mut passes = BTreeSet::new();
        for pass in &self.passes {
            require(
                passes.insert((pass.subshader, pass.pass, &pass.variant)),
                "duplicate source pass/variant",
            )?;
            pass.validate()?;
        }
        Ok(())
    }
    /// Call validate first. Sorting preserves source occurrence identity and does
    /// not resolve duplicate names, pending references, or saved render states.
    pub fn normalize(&mut self) {
        self.properties
            .sort_unstable_by_key(|property| property.source_slot);
        for property in &mut self.properties {
            property.value.normalize();
        }
        self.bindings
            .sort_unstable_by_key(TextureBinding::source_slot);
        self.tags.sort_unstable_by_key(|tag| tag.source_slot);
        self.keywords.sort();
        self.disabled_passes.sort();
        self.passes.sort_by(|a, b| {
            (a.subshader, a.pass, &a.variant).cmp(&(b.subshader, b.pass, &b.variant))
        });
        for pass in &mut self.passes {
            pass.keywords.sort();
            pass.raw_states
                .sort_unstable_by_key(|state| (state.field, state.target));
            for state in &mut pass.raw_states {
                state.expression.normalize();
            }
            pass.effective.normalize();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{SourceOrigin, TextureRef, UvTransform};
    use super::*;
    use serde_json::json;

    fn id(value: i64) -> SourceObjectId {
        SourceObjectId::new(
            SourceOrigin::Original,
            "ab".repeat(32),
            "Shared.assets".into(),
            value,
        )
        .unwrap()
    }
    fn evidence() -> Evidence {
        Evidence {
            source: id(2),
            locator: "passes/0".into(),
        }
    }
    fn pending<T>() -> Resolution<T> {
        Resolution::Pending {
            reason: "not evaluated".into(),
        }
    }
    fn effective() -> EffectiveRenderState {
        EffectiveRenderState {
            cull: pending(),
            front_face: pending(),
            depth_compare: pending(),
            depth_write: pending(),
            depth_clip: pending(),
            blend_targets: vec![BlendTarget {
                target: 0,
                enabled: pending(),
                source_rgb: pending(),
                destination_rgb: pending(),
                operation_rgb: pending(),
                source_alpha: pending(),
                destination_alpha: pending(),
                operation_alpha: pending(),
                color_mask: pending(),
            }],
            blend_constants: pending(),
            alpha_to_coverage: pending(),
            alpha_clip: pending(),
            depth_bias: pending(),
            stencil: pending(),
        }
    }
    fn material() -> MaterialInput {
        MaterialInput {
            source_material: id(1),
            shader: ShaderRef::Pending {
                requested: None,
                reason: "source shader unavailable".into(),
            },
            template: TemplateSelection::Pending {
                reason: "unknown template".into(),
            },
            properties: vec![],
            bindings: vec![],
            keywords: vec![],
            tags: vec![],
            render_queue: -1,
            disabled_passes: vec![],
            passes: vec![],
        }
    }
    fn scalar(slot: u32, value: f32) -> MaterialProperty {
        MaterialProperty {
            source_slot: slot,
            property: "_ZWrite".into(),
            value: PropertyValue::Scalar {
                value,
                encoding: ValueEncoding::Unknown,
            },
        }
    }
    fn pass() -> PassInput {
        PassInput {
            subshader: 0,
            pass: 0,
            variant: "synthetic".into(),
            lod: Some(300),
            name: "FORWARD".into(),
            light_mode: Some("ForwardBase".into()),
            keywords: vec![],
            raw_states: vec![],
            effective: effective(),
        }
    }

    #[test]
    fn pending_null_and_confirmed_shader_identity_are_distinct() {
        let mut input = material();
        input.validate().unwrap();
        input.shader = ShaderRef::Null {};
        input.validate().unwrap();
        input.template = TemplateSelection::Confirmed {
            shader: id(2),
            template_id: "synthetic".into(),
            version: "1".into(),
            workflow: Workflow::SyntheticOpaqueUnlit,
            evidence: Box::new(evidence()),
        };
        assert!(input.validate().is_err());
        input.shader = ShaderRef::Resolved { key: id(2) };
        input.validate().unwrap();
        input.shader = ShaderRef::Resolved { key: id(3) };
        assert!(input.validate().is_err());
    }
    #[test]
    fn source_occurrences_preserve_duplicate_names_and_rgba() {
        let mut input = material();
        input.properties = vec![
            scalar(7, 1.0),
            scalar(2, 0.0),
            MaterialProperty {
                source_slot: 8,
                property: "_Color".into(),
                value: PropertyValue::Color {
                    rgba: [2.0, -0.0, 0.25, 0.125],
                    encoding: ValueEncoding::Unknown,
                },
            },
        ];
        input.tags = vec![
            Tag {
                source_slot: 3,
                key: "RenderType".into(),
                value: "A".into(),
            },
            Tag {
                source_slot: 1,
                key: "RenderType".into(),
                value: "B".into(),
            },
        ];
        input.validate().unwrap();
        input.normalize();
        assert_eq!(
            input
                .properties
                .iter()
                .map(|p| p.source_slot)
                .collect::<Vec<_>>(),
            [2, 7, 8]
        );
        assert_eq!(input.tags[0].value, "B");
        if let PropertyValue::Color { rgba, .. } = &input.properties[2].value {
            assert_eq!(rgba[1].to_bits(), 0);
            assert_eq!(rgba[3], 0.125);
        } else {
            panic!()
        }
        input.properties.push(scalar(2, 1.0));
        assert!(input.validate().is_err());
    }
    #[test]
    fn named_raw_zero_never_changes_authored_one_or_effective_pending() {
        let mut input = material();
        input.properties.push(scalar(0, 1.0));
        let mut state = pass();
        state.raw_states.push(RawState {
            field: StateField::DepthWrite,
            target: None,
            expression: StateExpression::Property {
                property: "_ZWrite".into(),
                raw_value: 0.0,
                evidence: evidence(),
            },
        });
        input.passes.push(state);
        input.validate().unwrap();
        input.normalize();
        assert!(matches!(
            input.passes[0].effective.depth_write,
            Resolution::Pending { .. }
        ));
        assert!(matches!(
            input.properties[0].value,
            PropertyValue::Scalar { value: 1.0, .. }
        ));
        input.passes[0].effective.depth_write = Resolution::Resolved {
            value: true,
            evidence: evidence(),
        };
        input.validate().unwrap();
        assert!(matches!(
            input.passes[0].raw_states[0].expression,
            StateExpression::Property { raw_value: 0.0, .. }
        ));
    }
    #[test]
    fn nonfinite_values_and_empty_evidence_are_rejected() {
        let mut input = material();
        input.properties.push(scalar(0, f32::NAN));
        assert!(input.validate().is_err());
        input.properties[0] = scalar(0, f32::INFINITY);
        assert!(input.validate().is_err());
        input.properties.clear();
        let mut state = pass();
        state.effective.alpha_clip = Resolution::Resolved {
            value: AlphaClip::Threshold { value: f32::NAN },
            evidence: evidence(),
        };
        input.passes.push(state);
        assert!(input.validate().is_err());
        input.passes[0].effective.alpha_clip = Resolution::Resolved {
            value: AlphaClip::Disabled {},
            evidence: Evidence {
                source: id(2),
                locator: "".into(),
            },
        };
        assert!(input.validate().is_err());
    }
    #[test]
    fn rgb_alpha_blend_and_opaque_alpha_policy_are_independent() {
        let mut state = pass();
        state.effective.alpha_clip = Resolution::Resolved {
            value: AlphaClip::Disabled {},
            evidence: evidence(),
        };
        state.effective.blend_targets[0].source_rgb = Resolution::Resolved {
            value: BlendFactor::SourceAlpha,
            evidence: evidence(),
        };
        state.effective.blend_targets[0].source_alpha = Resolution::Resolved {
            value: BlendFactor::One,
            evidence: evidence(),
        };
        state.validate().unwrap();
        let json = serde_json::to_value(state).unwrap();
        assert_eq!(
            json["effective"]["blend_targets"][0]["source_rgb"]["value"],
            "source_alpha"
        );
        assert_eq!(
            json["effective"]["blend_targets"][0]["source_alpha"]["value"],
            "one"
        );
        assert_eq!(json["effective"]["alpha_clip"]["value"]["kind"], "disabled");
    }
    #[test]
    fn budgets_duplicate_state_and_mrt_target_are_checked() {
        let mut input = material();
        input.properties = (0..=MAX_PROPERTIES)
            .map(|i| scalar(i as u32, 0.0))
            .collect();
        assert!(input.validate().is_err());
        let mut state = pass();
        state.raw_states.push(RawState {
            field: StateField::Cull,
            target: Some(0),
            expression: StateExpression::NotDeclared {},
        });
        assert!(state.validate().is_err());
        state.raw_states[0].target = None;
        state.validate().unwrap();
        state.raw_states.push(state.raw_states[0].clone());
        assert!(state.validate().is_err());
        state.raw_states.clear();
        state.effective.blend_targets[0].color_mask = Resolution::Resolved {
            value: 16,
            evidence: evidence(),
        };
        assert!(state.validate().is_err());
        state.effective.blend_targets[0].color_mask = pending();
        state
            .effective
            .blend_targets
            .push(state.effective.blend_targets[0].clone());
        assert!(state.validate().is_err());
    }
    #[test]
    fn duplicate_bindings_keywords_passes_and_control_strings_are_rejected() {
        let mut input = material();
        let binding = TextureBinding::new(
            0,
            "_MainTex".into(),
            TextureRef::Null,
            UvTransform::new([1.0; 2], [0.0; 2]).unwrap(),
        )
        .unwrap();
        input.bindings = vec![binding.clone(), binding];
        assert!(input.validate().is_err());
        input.bindings.clear();
        input.keywords = vec!["A".into(), "A".into()];
        assert!(input.validate().is_err());
        input.keywords = vec!["A\nB".into()];
        assert!(input.validate().is_err());
        input.keywords.clear();
        input.passes = vec![pass(), pass()];
        assert!(input.validate().is_err());
    }
    #[test]
    fn strict_wire_fields_and_unknown_semantics_do_not_silently_disappear() {
        assert!(serde_json::from_value::<ShaderRef>(json!({"kind":"null","extra":1})).is_err());
        assert!(
            serde_json::from_value::<StateExpression>(json!({"kind":"not_declared","value":0}))
                .is_err()
        );
        assert!(
            serde_json::from_value::<PropertyValue>(
                json!({"kind":"scalar","value":1,"encoding":"guessed"})
            )
            .is_err()
        );
        let input = material();
        let mut json = serde_json::to_value(&input).unwrap();
        json["unexpected"] = json!(true);
        assert!(serde_json::from_value::<MaterialInput>(json).is_err());
    }

    #[test]
    fn wire_collection_limits_apply_before_full_collection_decode() {
        let mut input = serde_json::to_value(material()).unwrap();
        input["properties"] = json!(vec![scalar(0, 0.0); MAX_PROPERTIES + 1]);
        assert!(
            serde_json::from_value::<MaterialInput>(input)
                .unwrap_err()
                .to_string()
                .contains("item budget")
        );
        let mut input = serde_json::to_value(pass()).unwrap();
        input["raw_states"] = json!(vec![
            RawState {
                field: StateField::DepthWrite,
                target: None,
                expression: StateExpression::NotDeclared {}
            };
            MAX_STATES + 1
        ]);
        assert!(
            serde_json::from_value::<PassInput>(input)
                .unwrap_err()
                .to_string()
                .contains("item budget")
        );
        let mut input = serde_json::to_value(effective()).unwrap();
        input["blend_targets"] = json!(vec![effective().blend_targets[0].clone(); 9]);
        assert!(
            serde_json::from_value::<EffectiveRenderState>(input)
                .unwrap_err()
                .to_string()
                .contains("item budget")
        );
    }
}
