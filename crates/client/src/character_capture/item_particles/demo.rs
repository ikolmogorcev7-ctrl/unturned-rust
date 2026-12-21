// Small authored source with different IDs, anchors, optics and timing.
const ASSET: &str = "1234567890abcdef1234567890abcdef";
const HELD: &str = "22222222222222222222222222222222";
const ITEM: &str = "33333333333333333333333333333333";
fn synthetic(view: View) -> Source<'static> {
    let held = !matches!(view, View::Ground | View::Inventory);
    Source {
        id: 7,
        asset_guid: ASSET,
        view,
        model_guid: if held { HELD } else { ITEM },
        anchor: if held {
            "Attached/Root/Puff"
        } else {
            "Loose/Puff"
        },
        node: if held {
            Node::Equip { parent: 1, node: 2 }
        } else {
            Node::Item(2)
        },
    }
}
fn document() -> Value {
    let tex = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    let mat = "dddddddddddddddddddddddddddddddd";
    let model = |view| {
        let src = synthetic(view);
        json!({"guid":src.model_guid,"root":"1","anchor":src.anchor,"path":if view==View::Ground{"demo/Loose.prefab"}else{"demo/Attached.prefab"},
           "node":"2","offset_native":[0,0,0.5],"lod0":0.3,"prewarm":view==View::Ground,"moveWithTransform":0,
           "max_particles":10,"particle":"3","renderer":"4","lod1":0.1,"reference_native":[0,0,0],"group_size":1})
    };
    json!({"schema":1,"units":"native metres seconds radians xyzw. angles below are source billboard angles",
      "models":[{"id":7,"guid":ASSET,"models":{"item":model(View::Ground),"equip":model(View::First)},
        "parent":1,"node":2,"material":mat,"texture":tex,"audio":null,"audio_use":"","warmth":0,
        "dat":"","dat_sha256":"","actions":[],"instance":"test","reward":0,"hook":""}],
      "visibility":{"ground":{"model":"item","layer":2},"inventory":{"model":"item","layer":2,"snapshot":true},
        "first":{"model":"equip","layer":3},"third":{"model":"equip","layer":4},
        "inspect":{"model":"equip","layer":5},"require_lod":0},
      "simulation":{"space":"local","scaling":"hierarchy","culling":"automatic","length":4,"speed":1,
        "loop":true,"play_on_awake":true,"delay":0,"auto_seed":true,"limit":10,"duration":[2,2],"per_second":[2,2],
        "initial_speed":0,"initial_size":0.4,"gravity":0,"angle":[0.5,0.5],"angular_speed":[-0.25,-0.25],
        "shape":"circle","radius":0.25,"thickness":1,"arc_deg":360,"random_arc":true,"force_world_y":[2,2],
        "force_randomize_per_frame":false,"external_multiplier":0.5,"external_mask":4294967295u32,
        "size_time_value_in_out":[[0,0,0,0],[0.5,1,0,0],[1,0,0,0]],"rgb":[1,0.5,0.25],
        "alpha_time_u16_value":[[0,0],[16384,1],[32768,0.5],[49152,0],[65535,0]]},
      "render":{"material_id":"5","material":mat,"shader":"Particles/Standard Surface","queue":3000,"lighting":1,
        "z_write":0,"blend":[5,10],"soft_particles":0,"distortion":0,"mode":"view_billboard","allow_roll":true,
        "flip_x":0.5,"min_size":0,"max_size":0.5,
        "texture":{"path_id":"6","asset":"demo/texture.png","guid":tex,"sha256":sha256(b"source"),"format":4,"color_space":1,
        "filter":0,"aniso":16,"wrap":[1,1],"mip_bias":0,
        "mips":[{"width":2,"height":1,"sha256":sha256(&[9;8]),"bytes":8,"offset":0}],
        "file":"steam.rgba","layout":"RGBA8 top to bottom","uv_scale":[1,1],"uv_offset":[0,0]}}})
}
