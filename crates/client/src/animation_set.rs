//! A bounded configuration compiled at load time. No paths, devices or scripts in data.
use crate::{
    character_cpu::{ClipFile, parse_generation, read_input},
    ground_motion::{GroundBlend, GroundMotion},
};
use native_engine::player::MotionState;
use serde::Deserialize;
use std::path::Path;

// 64 KiB per encoded clip, at most 4 MiB of inputs. At most 32 base
// contributions can remain active during interrupted crossfades.
pub(crate) const MAX_CYCLES: usize = 32;
pub(crate) const MAX_GESTURES: usize = 32;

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
    cycles: Vec<Named<Cycle>>,
    #[serde(default)]
    gestures: Vec<Named<Gesture>>,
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

/// Only the local action controller interprets posture constraints.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RequiredStance {
    Stand,
    Crouch,
}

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

pub(crate) struct GestureClip {
    pub id: String,
    pub file: ClipFile,
    pub roots: Vec<u32>,
    pub hold: Option<Hold>,
}

pub(crate) struct AnimationSet {
    pub clips: Vec<ClipFile>,
    pub gestures: Vec<GestureClip>,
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
        playing: bool,
    ) {
        let target = if playing {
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
        if catalog.schema != 1
            || !(1..=MAX_CYCLES).contains(&catalog.cycles.len())
            || catalog.gestures.len() > MAX_GESTURES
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
        let mut gestures = Vec::new();
        for Named(g) in catalog.gestures {
            if g.roots.is_empty() || g.roots.len() > 255 {
                return Err("Invalid gesture branch count".into());
            }
            gestures.push(GestureClip {
                file: file(&g.id, &g.sha256)?,
                id: g.id,
                hold: g.hold.map(|h| h.0),
                roots: g.roots.into_iter().map(u32::from).collect(),
            });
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
            clips,
            gestures,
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
            controller.record_first_person(&mut hands, &state, false);
        }
        assert_eq!(hands.sample(1.), controller.sample(1.));
        for _ in 0..2 {
            controller.record(&state);
            controller.record_first_person(&mut hands, &state, true);
        }
        assert_eq!(&hands.sample(1.).unwrap()[..3], &[0., 0., 1.]);
        assert_eq!(&controller.sample(1.).unwrap()[..3], &[0., 1., 0.]);
        controller.record_first_person(&mut hands, &state, false);
        assert_eq!(&hands.sample(1.).unwrap()[..3], &[0., 0.25, 0.75]);
        assert_eq!(controller.sample(1.).unwrap()[1], 1.);
    }

    #[test]
    fn hold_is_an_explicit_action_policy() {
        let mut s = test_set();
        assert!(parse(s.clone()).unwrap().gestures[0].hold.is_none());
        s["gestures"][0]["hold"] = json!({"fade_ticks":15,"stance":"crouch"});
        assert_eq!(
            parse(s.clone()).unwrap().gestures[0].hold,
            Some(Hold {
                fade_ticks: 15,
                stance: Some(RequiredStance::Crouch),
                level_view: false
            })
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
        for (field, n) in [("cycles", MAX_CYCLES), ("gestures", MAX_GESTURES)] {
            let mut s = test_set();
            s[field] = json!(vec![s[field][0].clone(); n + 1]);
            assert!(parse(s).is_err());
        }
        let mut s = test_set();
        s["gestures"][0]["sha256"] = json!("bad");
        assert!(parse(s).is_err());
    }
}
