//! Same scalar collision kernel for every layout. No render, scheduler or I/O in samples.
//! A logical ID is kept outside the hot Body. Compare by ID even if iteration order differs.
use native_engine::{Aabb, Body, BoxSource, BoxView, Obstacles, integrate_body};
use std::{hint::black_box, time::Instant};

#[derive(Clone, Copy)]
struct Id(usize);
fn body(i: usize) -> Body {
    Body {
        position: [(i % 61) as f32, 1.0 + (i % 17) as f32, (i % 83) as f32],
        velocity: [(i % 7) as f32 - 3.0, -0.5, 1.0],
    }
}
trait Store: Default {
    fn insert(&mut self, i: usize);
    fn remove(&mut self, i: usize);
    fn step(&mut self, boxes: BoxView<'_>, sparse: bool);
    fn snapshot(&self) -> Vec<(usize, Body)>;
}
#[derive(Default)]
struct Slots {
    by_id: Vec<usize>,
    ids: Vec<usize>,
}
impl Slots {
    fn add(&mut self, i: usize) {
        if i == self.by_id.len() {
            self.by_id.push(0)
        }
        self.by_id[i] = self.ids.len();
        self.ids.push(i);
    }
    fn take(&mut self, i: usize) -> usize {
        let ix = self.by_id[i];
        self.ids.swap_remove(ix);
        if let Some(&moved) = self.ids.get(ix) {
            self.by_id[moved] = ix;
        }
        ix
    }
}
#[derive(Default)]
struct Aos {
    b: Vec<Body>,
    slots: Slots,
}
impl Store for Aos {
    fn insert(&mut self, i: usize) {
        self.b.push(body(i));
        self.slots.add(i)
    }
    fn remove(&mut self, i: usize) {
        self.b.swap_remove(self.slots.take(i));
    }
    fn step(&mut self, boxes: BoxView<'_>, sparse: bool) {
        if sparse {
            for id in (0..self.b.len()).step_by(8) {
                integrate_body(&mut self.b[self.slots.by_id[id]], boxes)
            }
        } else {
            for b in &mut self.b {
                integrate_body(b, boxes)
            }
        }
    }
    fn snapshot(&self) -> Vec<(usize, Body)> {
        self.slots
            .ids
            .iter()
            .copied()
            .zip(self.b.iter().cloned())
            .collect()
    }
}
#[derive(Default)]
struct Soa {
    p: Vec<[f32; 3]>,
    v: Vec<[f32; 3]>,
    slots: Slots,
}
impl Store for Soa {
    fn insert(&mut self, i: usize) {
        let b = body(i);
        self.p.push(b.position);
        self.v.push(b.velocity);
        self.slots.add(i)
    }
    fn remove(&mut self, i: usize) {
        let n = self.slots.take(i);
        self.p.swap_remove(n);
        self.v.swap_remove(n);
    }
    fn step(&mut self, boxes: BoxView<'_>, sparse: bool) {
        let update = |p: &mut [f32; 3], v: &mut [f32; 3]| {
            let mut b = Body {
                position: *p,
                velocity: *v,
            };
            integrate_body(&mut b, boxes);
            *p = b.position;
            *v = b.velocity;
        };
        if sparse {
            for id in (0..self.p.len()).step_by(8) {
                let i = self.slots.by_id[id];
                update(&mut self.p[i], &mut self.v[i]);
            }
        } else {
            for (p, v) in self.p.iter_mut().zip(&mut self.v) {
                update(p, v);
            }
        }
    }
    fn snapshot(&self) -> Vec<(usize, Body)> {
        self.slots
            .ids
            .iter()
            .copied()
            .enumerate()
            .map(|(i, id)| {
                (
                    id,
                    Body {
                        position: self.p[i],
                        velocity: self.v[i],
                    },
                )
            })
            .collect()
    }
}
#[derive(Default)]
struct Active;
#[derive(Default)]
struct Ecs {
    w: hecs::World,
    ids: Vec<hecs::Entity>,
}
impl Store for Ecs {
    fn insert(&mut self, i: usize) {
        let e = if i.is_multiple_of(8) {
            self.w.spawn((Id(i), body(i), Active))
        } else {
            self.w.spawn((Id(i), body(i)))
        };
        if i == self.ids.len() {
            self.ids.push(e)
        } else {
            self.ids[i] = e
        }
    }
    fn remove(&mut self, i: usize) {
        self.w.despawn(self.ids[i]).unwrap()
    }
    fn step(&mut self, boxes: BoxView<'_>, sparse: bool) {
        if sparse {
            for (_, b) in self.w.query_mut::<hecs::With<&mut Body, &Active>>() {
                integrate_body(b, boxes);
            }
        } else {
            for (_, b) in self.w.query_mut::<&mut Body>() {
                integrate_body(b, boxes);
            }
        }
    }
    fn snapshot(&self) -> Vec<(usize, Body)> {
        self.w
            .query::<(&Id, &Body)>()
            .iter()
            .map(|(_, (&Id(i), b))| (i, b.clone()))
            .collect()
    }
}
type Output = ([u128; 4], Vec<(usize, Body)>);
fn run<S: Store>(n: usize, boxes: BoxView<'_>) -> Output {
    let mut times = [0; 4];
    let start = Instant::now();
    let mut s = S::default();
    for i in 0..n {
        s.insert(i)
    }
    times[0] = start.elapsed().as_nanos();
    let start = Instant::now();
    for _ in 0..8 {
        black_box(&mut s).step(boxes, false)
    }
    times[1] = start.elapsed().as_nanos() / 8;
    let start = Instant::now();
    for i in (0..n).step_by(8) {
        s.remove(i)
    }
    for i in (0..n).step_by(8) {
        s.insert(i)
    }
    times[2] = start.elapsed().as_nanos();
    let start = Instant::now();
    for _ in 0..8 {
        black_box(&mut s).step(boxes, true)
    }
    times[3] = start.elapsed().as_nanos() / 8;
    let mut snap = s.snapshot();
    snap.sort_unstable_by_key(|r| r.0);
    (times, snap)
}
fn main() {
    println!("count,boxes,layout,stage,p50_ns,p95_ns,p99_ns");
    let tests: [fn(usize, BoxView<'_>) -> Output; 3] = [run::<Aos>, run::<Soa>, run::<Ecs>];
    for count in [0, 256] {
        let obs: Obstacles = (0..count)
            .map(|i| {
                let x = (i % 16) as f32 * 6.0;
                let z = (i / 16) as f32 * 6.0;
                Aabb {
                    min: [x, 0.0, z],
                    max: [x + 1.0, 2.0, z + 1.0],
                }
            })
            .collect();
        let boxes = obs.view();
        for n in [1024, 4096, 16384] {
            let mut rows: [[Vec<u128>; 4]; 3] = Default::default();
            let reference = run::<Aos>(n, boxes).1;
            for rep in 0..105 {
                for k in 0..3 {
                    let index = (k + rep) % 3;
                    let (timing, snap) = tests[index](n, boxes);
                    assert_eq!(snap, reference);
                    if rep >= 5 {
                        for (col, t) in rows[index].iter_mut().zip(timing) {
                            col.push(t)
                        }
                    }
                }
            }
            for (layout, stages) in ["aos", "soa", "hecs"].into_iter().zip(rows) {
                for (stage, mut values) in ["spawn", "step", "replace_eighth", "active_eighth"]
                    .into_iter()
                    .zip(stages)
                {
                    values.sort_unstable();
                    println!(
                        "{n},{count},{layout},{stage},{},{},{}",
                        values[49], values[94], values[98]
                    );
                }
            }
        }
    }
}
