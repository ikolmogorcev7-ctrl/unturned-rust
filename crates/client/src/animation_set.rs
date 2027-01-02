//! A bounded configuration compiled at load time. No paths, devices or scripts in data.
use crate::{
    character_cpu::{ClipFile, parse_generation, read_input},
    ground_motion::{GroundBlend, GroundMotion},
};
use native_engine::player::MotionState;
use serde::Deserialize;
use std::path::Path;

// Legacy inputs are limited to 68 KiB each. At most 32 base
// contributions can remain active during interrupted crossfades.
pub(crate) const MAX_CYCLES: usize = native_host::session_save::imported::BlendPhase::CAPACITY;
// Gestures, action bodies and optional first-person variants share this budget.
// 78 unique consumable actions plus the previous 32 overlay slots.
pub(crate) const MAX_OVERLAYS: usize = 112;

// Derived struct deserializers also accept positional arrays. Require named
// fields at every level and retain serde's duplicate-key checks.
struct Named<T>(T);
impl<'de, T: Deserialize<'de>> Deserialize<'de> for Named<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Fields<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Fields<T> {
            type Value = Named<T>;
            fn expecting(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                out.write_str("a JSON object with named fields")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                map: A,
            ) -> Result<Self::Value, A::Error> {
                T::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(Named)
            }
        }
        d.deserialize_map(Fields(std::marker::PhantomData))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    schema: u8,
    #[serde(default, deserialize_with = "present")]
    lean_joint: Option<usize>,
    #[serde(default, deserialize_with = "present")]
    look: Option<Named<crate::look_pose::LookJoints>>,
    cycles: Vec<Named<Cycle>>,
    #[serde(default)]
    gestures: Vec<Named<Gesture>>,
    #[serde(default)]
    actions: Vec<Named<Action>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Cycle {
    id: String,
    sha256: String,
    when: Named<Condition>,
    fade_ticks: u8,
}

// An omitted condition means wildcard. A misspelled or null value must fail.
fn present<'de, T: Deserialize<'de>, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Condition {
    #[serde(deserialize_with = "present")]
    role: Option<GroundMotion>,
    #[serde(deserialize_with = "present")]
    grounded: Option<bool>,
}

pub(crate) use native_engine::gestures::RequiredStance;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Hold {
    pub fade_ticks: u8,
    #[serde(default, deserialize_with = "present")]
    pub stance: Option<RequiredStance>,
    #[serde(default)]
    pub level_view: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Gesture {
    id: String,
    sha256: String,
    roots: Vec<u8>,
    #[serde(default, deserialize_with = "present")]
    hold: Option<Named<Hold>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    #[serde(default)]
    packed: bool,
    id: String,
    sha256: String,
    roots: Vec<u8>,
    #[serde(default)]
    first_person_base: HandBase,
    #[serde(default, deserialize_with = "present")]
    first_person: Option<Named<HandClip>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HandClip {
    #[serde(default)]
    packed: bool,
    id: String,
    sha256: String,
    roots: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum HandBase {
    #[default]
    Motion,
    Idle,
}

/// Variants can only be reached through their parent action. Only the leading
/// gesture entries are selectable by the menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OverlayRole {
    Gesture(Option<Hold>),
    Action {
        hands: Option<usize>,
        base: HandBase,
    },
    Hands,
}

pub(crate) struct OverlayClip {
    pub id: String,
    pub file: ClipFile,
    pub roots: Vec<u32>,
    pub role: OverlayRole,
}

pub(crate) struct AnimationSet {
    pub lean_joint: Option<usize>,
    pub look: Option<crate::look_pose::LookJoints>,
    pub clips: Vec<ClipFile>,
    pub overlays: Vec<OverlayClip>,
    pub controller: Controller,
}

#[derive(Clone, Copy)]
struct Choice {
    slot: u8,
    fade: u8,
}

/// Each game role can choose different poses on support and in the air.
/// Resolving predicates once avoids searching the descriptor at each tick.
pub(crate) struct Controller {
    choices: [[Choice; 2]; GroundMotion::WITH_CLIMB.len()],
    names: Vec<String>,
    blend: GroundBlend<MAX_CYCLES>,
}

impl Controller {
    pub fn initial_slot(&self) -> usize {
        usize::from(self.choices[GroundMotion::IdleStand as usize][1].slot)
    }

    fn choice(&self, state: &MotionState) -> Option<Choice> {
        GroundMotion::for_player(state)
            .map(|role| self.choices[role as usize][usize::from(state.grounded)])
    }

    pub fn record(&mut self, state: &MotionState) {
        if let Some(choice) = self.choice(state) {
            self.blend.retarget(choice.slot, choice.fade);
        }
    }

    pub fn sample(&self, alpha: f32) -> Option<[f32; MAX_CYCLES]> {
        self.blend.sample(alpha)
    }
    pub(crate) fn phase(&self) -> native_host::session_save::imported::BlendPhase {
        self.blend.phase(self.names.len())
    }
    pub(crate) fn resume_phase(
        &mut self,
        phase: &native_host::session_save::imported::BlendPhase,
    ) -> Result<(), &'static str> {
        self.blend.resume_phase(phase, self.names.len())
    }
    pub fn first_person_track(&self) -> GroundBlend<MAX_CYCLES> {
        let mut track = GroundBlend::new(GroundMotion::IdleStand);
        track.retarget(self.initial_slot() as u8, 0);
        track
    }

    /// PlayerAnimator.cs:1375-1391 (SDK c8f74c43). A gesture overlays
    /// standing idle in the viewmodel. The body's locomotion keeps running.
    pub fn record_first_person(
        &self,
        track: &mut GroundBlend<MAX_CYCLES>,
        state: &MotionState,
        base: HandBase,
    ) {
        let target = if base == HandBase::Idle {
            Some(self.choices[GroundMotion::IdleStand as usize][1])
        } else {
            self.choice(state)
        };
        if let Some(choice) = target {
            track.retarget(choice.slot, choice.fade);
        }
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }
}

impl AnimationSet {
    pub fn load(dir: &Path, hash: [u8; 32]) -> Result<Self, String> {
        let bytes = read_input(
            &dir.join("animations.json"),
            "animation set",
            32 * 1024,
            Some(hash),
        )?;
        Self::parse(dir, &bytes)
    }

    fn parse(dir: &Path, bytes: &[u8]) -> Result<Self, String> {
        let Named(catalog): Named<Catalog> =
            serde_json::from_slice(bytes).map_err(|e| format!("Animation set: {e}"))?;
        if catalog.lean_joint.is_some() && catalog.look.is_some() {
            return Err("Use either look or legacy lean_joint".into());
        }
        let variants = catalog
            .actions
            .iter()
            .filter(|a| a.0.first_person.is_some())
            .count();
        let overlay_count = catalog.gestures.len() + catalog.actions.len() + variants;
        if catalog.schema != 1
            || !(1..=MAX_CYCLES).contains(&catalog.cycles.len())
            || overlay_count > MAX_OVERLAYS
        {
            return Err("Unsupported animation set schema or clip budget".into());
        }
        let mut ids = std::collections::BTreeSet::new();
        let mut file = |id: &str, hash: &str| -> Result<ClipFile, String> {
            if !(1..=48).contains(&id.len())
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
                || !ids.insert(id.to_owned())
            {
                return Err(format!("Invalid or duplicate animation id {id:?}"));
            }
            Ok(ClipFile {
                path: dir.join(format!("anim_{id}.json")),
                sha256: Some(parse_generation(hash)?),
            })
        };
        let mut choices = [[None; 2]; GroundMotion::WITH_CLIMB.len()];
        let mut names = Vec::new();
        let mut clips = Vec::new();
        for (i, Named(c)) in catalog.cycles.into_iter().enumerate() {
            clips.push(file(&c.id, &c.sha256)?);
            let Named(when) = c.when;
            let mut used = false;
            for role in GroundMotion::WITH_CLIMB {
                if when.role.is_some_and(|r| r != role) {
                    continue;
                }
                for grounded in [false, true] {
                    if when.grounded.is_some_and(|g| g != grounded) {
                        continue;
                    }
                    let entry = &mut choices[role as usize][usize::from(grounded)];
                    if entry.is_none() {
                        *entry = Some(Choice {
                            slot: i as u8,
                            fade: c.fade_ticks,
                        });
                        used = true;
                    }
                }
            }
            if !used {
                return Err(format!("Unreachable animation rule {}", c.id));
            }
            names.push(c.id);
        }
        if choices.iter().flatten().any(Option::is_none) {
            return Err("Incomplete animation rules: add a final fallback".into());
        }
        let choices = choices.map(|row| row.map(|x| x.expect("coverage checked")));
        let mut overlays = Vec::with_capacity(overlay_count);
        let mut push = |id: String,
                        sha256: String,
                        roots: Vec<u8>,
                        role,
                        packed: bool|
         -> Result<usize, String> {
            if roots.is_empty() || roots.len() > 255 {
                return Err("Invalid overlay branch count".into());
            }
            let index = overlays.len();
            let mut input = file(&id, &sha256)?;
            if packed {
                input.path.set_extension("bin");
            }
            overlays.push(OverlayClip {
                file: input,
                id,
                roots: roots.into_iter().map(u32::from).collect(),
                role,
            });
            Ok(index)
        };
        for Named(g) in catalog.gestures {
            push(
                g.id,
                g.sha256,
                g.roots,
                OverlayRole::Gesture(g.hold.map(|h| h.0)),
                false,
            )?;
        }
        for Named(a) in catalog.actions {
            let hands = a
                .first_person
                .map(|Named(h)| push(h.id, h.sha256, h.roots, OverlayRole::Hands, h.packed))
                .transpose()?;
            push(
                a.id,
                a.sha256,
                a.roots,
                OverlayRole::Action {
                    hands,
                    base: a.first_person_base,
                },
                a.packed,
            )?;
        }
        let mut controller = Controller {
            choices,
            names,
            blend: GroundBlend::new(GroundMotion::IdleStand),
        };
        controller
            .blend
            .retarget(controller.initial_slot() as u8, 0);
        Ok(Self {
            lean_joint: catalog.lean_joint,
            look: catalog.look.map(|v| v.0),
            clips,
            overlays,
            controller,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use native_engine::{Player, PlayerInput};
    use serde_json::{Value, json};

    fn test_set() -> Value {
        let hash = "a3".repeat(32);
        json!({"schema":1,"cycles":[
            {"id":"air","sha256":hash,"when":{"grounded":false},"fade_ticks":0},
            {"id":"walk","sha256":hash,"when":{"role":"move_walk"},"fade_ticks":4},
            {"id":"still","sha256":hash,"when":{},"fade_ticks":2}
        ],"gestures":[{"id":"test","sha256":hash,"roots":[1,2]}]})
    }
    fn parse(value: Value) -> Result<AnimationSet, String> {
        AnimationSet::parse(Path::new("root"), &serde_json::to_vec(&value).unwrap())
    }

    #[test]
    fn look_binding_is_named_complete_and_disjoint_from_legacy_lean() {
        let mut spec = test_set();
        for bad in [
            json!(null),
            json!([4, 5, 6, 7, 8]),
            json!({"spine":4,"skull":5}),
        ] {
            spec["look"] = bad;
            assert!(parse(spec.clone()).is_err());
        }
        spec["look"] =
            json!({"spine":4,"skull":5,"left_shoulder":6,"right_shoulder":7,"spine_hook":8});
        assert_eq!(parse(spec.clone()).unwrap().look.unwrap().spine_hook, 8);
        spec["lean_joint"] = json!(4);
        assert!(parse(spec).is_err());
    }

    #[test]
    fn lean_joint_is_an_optional_explicit_binding() {
        let mut spec = test_set();
        assert_eq!(parse(spec.clone()).unwrap().lean_joint, None);
        spec["lean_joint"] = json!(9);
        assert_eq!(parse(spec.clone()).unwrap().lean_joint, Some(9));
        spec["lean_joint"] = json!(null);
        assert!(parse(spec).is_err());
    }

    #[test]
    fn rules_choose_pose_and_duration_by_data() {
        let set = parse(test_set()).unwrap();
        assert_eq!(set.clips[2].path, Path::new("root").join("anim_still.json"));
        let mut controller = set.controller;
        let mut state = Player::spawn([0.; 3]).motion_state(PlayerInput::default());
        assert_eq!(controller.sample(0.).unwrap()[2], 1.);
        state.requested_moving = true;
        controller.record(&state);
        assert_eq!(&controller.sample(1.).unwrap()[..3], &[0., 0.25, 0.75]);
        state.requested_moving = false;
        controller.record(&state);
        assert_eq!(&controller.sample(1.).unwrap()[..3], &[0., 0.125, 0.875]);
        state.grounded = false;
        controller.record(&state);
        assert_eq!(&controller.sample(1.).unwrap()[..3], &[1., 0., 0.]);
    }

    #[test]
    fn first_person_actions_do_not_retarget_the_body_or_reset_its_walk() {
        let mut controller = parse(test_set()).unwrap().controller;
        let mut hands = controller.first_person_track();
        let mut state = Player::spawn([0.; 3]).motion_state(PlayerInput::default());
        state.requested_moving = true;
        for _ in 0..4 {
            controller.record(&state);
            controller.record_first_person(&mut hands, &state, HandBase::Motion);
        }
        assert_eq!(hands.sample(1.), controller.sample(1.));
        for _ in 0..2 {
            controller.record(&state);
            controller.record_first_person(&mut hands, &state, HandBase::Idle);
        }
        assert_eq!(&hands.sample(1.).unwrap()[..3], &[0., 0., 1.]);
        assert_eq!(&controller.sample(1.).unwrap()[..3], &[0., 1., 0.]);
        controller.record_first_person(&mut hands, &state, HandBase::Motion);
        assert_eq!(&hands.sample(1.).unwrap()[..3], &[0., 0.25, 0.75]);
        assert_eq!(controller.sample(1.).unwrap()[1], 1.);
    }

    #[test]
    fn load_actions_with_shared_and_distinct_hands_without_gestures() {
        let hash = "a3".repeat(32);
        let mut s = test_set();
        s.as_object_mut().unwrap().remove("gestures");
        s["actions"] = json!([
            {"id":"inspect","sha256":hash,"roots":[1]},
            {"id":"reach","sha256":hash,"roots":[2],"first_person_base":"idle",
             "first_person":{"id":"reach_view","sha256":hash,"roots":[3,4]}}
        ]);
        let a = parse(s).unwrap().overlays;
        assert_eq!(
            a[0].role,
            OverlayRole::Action {
                hands: None,
                base: HandBase::Motion
            }
        );
        assert_eq!(
            a[2].role,
            OverlayRole::Action {
                hands: Some(1),
                base: HandBase::Idle
            }
        );
        assert_eq!(a[1].role, OverlayRole::Hands);
        assert_eq!(a[1].roots, [3, 4]);
        assert_eq!(
            a[1].file.path,
            Path::new("root").join("anim_reach_view.json")
        );
    }

    #[test]
    fn only_actions_and_views_can_opt_in_to_packed_data() {
        let mut s = test_set();
        let hash = "a3".repeat(32);
        s["actions"] = json!([{"id":"inspect","sha256":hash,"roots":[1],"packed":true,
            "first_person":{"id":"hand","sha256":hash,"roots":[2],"packed":true}}]);
        let bank = parse(s.clone()).unwrap();
        for name in ["hand", "inspect"] {
            let a = bank.overlays.iter().find(|a| a.id == name).unwrap();
            assert!(a.file.path.ends_with(format!("anim_{name}.bin")));
        }
        for field in ["gestures", "cycles"] {
            let mut invalid = s.clone();
            invalid[field][0]["packed"] = json!(true);
            assert!(parse(invalid).is_err());
        }
        s["actions"][0]["packed"] = json!(1);
        assert!(parse(s).is_err());
    }

    #[test]
    fn variants_share_id_and_memory_budgets_and_require_strict_fields() {
        let hash = "a3".repeat(32);
        let mut s = test_set();
        s["actions"] = json!([{"id":"inspect","sha256":hash,"roots":[1],
            "first_person":{"id":"hand","sha256":hash,"roots":[2]}}]);
        for (key, value) in [
            ("id", json!("test")),
            ("hold", json!({})),
            ("roots", json!([])),
            ("first_person", json!(null)),
            ("first_person_base", json!("walk")),
            ("first_person", json!(["hands", hash, [2]])),
        ] {
            let mut invalid = s.clone();
            invalid["actions"][0][key] = value;
            assert!(parse(invalid).is_err());
        }
        for (key, value) in [
            ("id", json!("inspect")),
            ("id", json!("../x")),
            ("id", json!("still")),
            ("sha256", json!("oops")),
            ("roots", json!([])),
            ("extra", json!(null)),
        ] {
            let mut invalid = s.clone();
            invalid["actions"][0]["first_person"][key] = value;
            assert!(parse(invalid).is_err());
        }
        s["gestures"] = json!(
            (0..MAX_OVERLAYS - 2)
                .map(|i| json!({"id":format!("g{i}"),"sha256":hash,"roots":[1]}))
                .collect::<Vec<_>>()
        );
        assert_eq!(parse(s.clone()).unwrap().overlays.len(), MAX_OVERLAYS);
        s["gestures"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id":"one_more","sha256":hash,"roots":[1]}));
        assert!(parse(s).err().unwrap().contains("clip budget"));
    }

    #[test]
    fn hold_is_an_explicit_action_policy() {
        let mut s = test_set();
        assert_eq!(
            parse(s.clone()).unwrap().overlays[0].role,
            OverlayRole::Gesture(None)
        );
        s["gestures"][0]["hold"] = json!({"fade_ticks":15,"stance":"crouch"});
        assert_eq!(
            parse(s.clone()).unwrap().overlays[0].role,
            OverlayRole::Gesture(Some(Hold {
                fade_ticks: 15,
                stance: Some(RequiredStance::Crouch),
                level_view: false
            }))
        );
        for value in [
            json!(null),
            json!([15]),
            json!({}),
            json!({"fade_ticks":256}),
            json!({"fade_ticks":0,"stance":null}),
            json!({"fade_ticks":2,"typo":1}),
        ] {
            s["gestures"][0]["hold"] = value;
            assert!(parse(s.clone()).is_err());
        }
    }

    #[test]
    fn reject_anonymous_entries_and_duplicate_fields() {
        let hash = "a3".repeat(32);
        let mut s = test_set();
        s["cycles"][0] = json!(["air",hash,{"grounded":false},0]);
        assert!(parse(s).is_err());
        let mut s = test_set();
        s["cycles"][2]["when"] = json!([]);
        assert!(parse(s).is_err());
        let mut s = test_set();
        s["gestures"][0] = json!(["test", hash, [1, 2]]);
        assert!(parse(s).is_err());
        let s = test_set()
            .to_string()
            .replace("\"grounded\":false", "\"grounded\":true,\"grounded\":false");
        assert!(AnimationSet::parse(Path::new("root"), s.as_bytes()).is_err());
    }

    #[test]
    fn reject_invalid_ids_incomplete_or_unreachable_rules_and_unbounded_banks() {
        for id in ["../outside", "con.txt", "Air", "still", "", "has space"] {
            let mut s = test_set();
            s["gestures"][0]["id"] = json!(id);
            assert!(parse(s).is_err());
        }
        for condition in [
            json!({"floor":true}),
            json!({"grounded":null}),
            json!({"role":"unknown"}),
            json!({}),
        ] {
            let mut s = test_set();
            s["cycles"][0]["when"] = condition;
            assert!(parse(s).is_err());
        }
        let mut s = test_set();
        s["cycles"].as_array_mut().unwrap().pop();
        assert!(parse(s).is_err());
        for (field, n) in [("cycles", MAX_CYCLES), ("gestures", MAX_OVERLAYS)] {
            let mut s = test_set();
            s[field] = json!(vec![s[field][0].clone(); n + 1]);
            assert!(parse(s).is_err());
        }
        let mut s = test_set();
        s["gestures"][0]["sha256"] = json!("bad");
        assert!(parse(s).is_err());
    }
}
