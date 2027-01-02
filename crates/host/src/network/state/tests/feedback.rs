//! Private item results across different delivery and presentation schedules.
use super::*;

mod clothing;
mod delivery;
mod equipment;
mod history;
mod pickup;

const X: u32 = 2;
const Y: u32 = 1;
fn two_items() -> Vec<u8> {
    let shape = json!({"half":[0.28,0.28,0.28],"center":[0,0,0],"height":0.28,"pivot":[0,0,0]});
    serde_json::to_vec(&json!({
        "schema":1,"hands":{"page":2,"size":[5,3]},"nearby":{"page":8,"size":[8,16]},
        "catalog":[
            {"definition":{"id":13,"size":[1,1]},"usable":false,"ground":shape},
            {"definition":{"id":45,"size":[1,1]},"usable":false,"ground":shape}
        ],
        "items":[],"shortcuts":[null,null,null,null,null,null,null,null],
        "spawns":[
            {"kind":45,"position":[0.,0.,-3.],"yaw":0.,"quality":83,"fill_percent":61},
            {"kind":13,"position":[0.,0.,-1.5],"yaw":0.,"quality":57,"fill_percent":32}
        ]
    }))
    .unwrap()
}

fn show(feed: &mut PanelFeed, p: &Peer) -> PanelState {
    feed.present(&p.m.snapshot().unwrap(), None, |_, _| {
        panic!("closed inventory")
    })
    .unwrap()
}
