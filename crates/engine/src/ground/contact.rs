//! Contact polygon of an oriented item box and nearby static geometry.
//! Work in the principal frame of the box. Clipping also finds a tabletop
//! edge crossing the middle of a face, even when no box vertex is supported.
use crate::{collision::StaticTriangleScene, terrain::HeightField};
use glam::{Mat3, Vec3};

#[derive(Clone, Copy)]
pub struct DropWorld<'a> {
    pub boxes: &'a dyn crate::BoxSource,
    pub triangles: Option<&'a StaticTriangleScene>,
    pub terrain: Option<&'a HeightField>,
}

impl Default for DropWorld<'_> {
    fn default() -> Self {
        Self {
            boxes: &[],
            triangles: None,
            terrain: None,
        }
    }
}

// Half a millimetre allows a resting face to share the load across seams.
pub(super) const SKIN: f32 = 0.0005;
// Four face contacts each for a floor and two adjoining walls.
const LIMIT: usize = 12;

#[derive(Clone, Copy, Default)]
pub(super) struct Contact {
    pub arm: Vec3,
    pub normal: Vec3,
    pub depth: f32,
    pub impulse: Vec3,
}

pub(super) struct Contacts {
    points: [Contact; LIMIT],
    len: usize,
}

impl Contacts {
    pub fn all(&mut self) -> &mut [Contact] {
        &mut self.points[..self.len]
    }

    fn add(&mut self, p: Contact) {
        for other in self.all() {
            if other.arm.distance_squared(p.arm) < 1e-6 && other.normal.dot(p.normal) > 0.999 {
                other.depth = other.depth.max(p.depth);
                return;
            }
        }
        if self.len < LIMIT {
            self.points[self.len] = p;
            self.len += 1;
        } else {
            // On dense meshes keep the deepest constraints with stable ties.
            let mut least = 0;
            for i in 1..LIMIT {
                if self.points[i].depth < self.points[least].depth {
                    least = i;
                }
            }
            if self.points[least].depth < p.depth {
                self.points[least] = p;
            }
        }
    }
}

impl DropWorld<'_> {
    pub(super) fn contacts_with_floor(
        self,
        center: Vec3,
        frame: Mat3,
        half: Vec3,
        flat: bool,
    ) -> Contacts {
        let mut contacts = Contacts {
            points: [Contact::default(); LIMIT],
            len: 0,
        };
        let extent = frame.abs() * half + Vec3::splat(SKIN * 2.);
        let lo = center - extent;
        let hi = center + extent;
        let inverse = frame.transpose();
        let face = |vertices: [[f32; 3]; 3]| {
            let v = vertices.map(Vec3::from_array);
            let min = v[0].min(v[1]).min(v[2]);
            let max = v[0].max(v[1]).max(v[2]);
            if min.cmpgt(hi).any() || max.cmplt(lo).any() {
                return;
            }
            intersect(
                v.map(|p| inverse * (p - center)),
                half,
                frame,
                &mut contacts,
            );
        };
        self.visit_faces(lo, hi, flat, face);
        contacts
    }

    /// Check the exact vertical path of a newly placed box. The centre
    /// being off the field does not rule out a mesh or a supported edge.
    pub(super) fn supports_fall(self, center: Vec3, frame: Mat3, half: Vec3) -> bool {
        let extent = frame.abs() * half + Vec3::splat(SKIN * 2.);
        let lo = (center - extent).with_y(-crate::POSITION_LIMITS[1]);
        let mut supported = false;
        self.visit_faces(lo, center + extent, false, |face| {
            if !supported {
                supported = landing::below(face, center, frame, half);
            }
        });
        supported
    }

    fn visit_faces(self, lo: Vec3, hi: Vec3, flat: bool, mut face: impl FnMut([[f32; 3]; 3])) {
        // The same implicit y=0 plane used by Movement in a standalone world.
        if flat && lo.y <= 0. && hi.y >= 0. {
            let a = [lo.x - 1., 0., lo.z - 1.];
            let b = [hi.x + 1., 0., hi.z + 1.];
            face([a, [a[0], 0., b[2]], b]);
            face([a, b, [b[0], 0., a[2]]]);
        }
        if let Some(scene) = self.triangles {
            scene.visit_bounds(lo.to_array(), hi.to_array(), &mut face);
        }
        if let Some(terrain) = self.terrain {
            let [ox, oz] = terrain.origin();
            let [nx, nz] = terrain.dimensions();
            let range = |a: f32, b: f32, o: f32, n: usize| {
                let start = ((a - o) / terrain.spacing()).floor() as usize;
                let end = ((b - o) / terrain.spacing()).ceil() as usize;
                start..end.min(n - 1)
            };
            for z in range(lo.z, hi.z, oz, nz) {
                for x in range(lo.x, hi.x, ox, nx) {
                    if let Some(pair) = terrain.cell_triangles(x, z) {
                        pair.into_iter().for_each(&mut face);
                    }
                }
            }
        }
        for (_, b) in self
            .boxes
            .view()
            .query(lo.as_dvec3().to_array(), hi.as_dvec3().to_array())
        {
            let min = Vec3::from_array(b.min);
            let max = Vec3::from_array(b.max);
            if min.cmpgt(hi).any() || max.cmplt(lo).any() {
                continue;
            }
            for axis in 0..3 {
                let u = (axis + 1) % 3;
                let v = (axis + 2) % 3;
                for level in [min[axis], max[axis]] {
                    if level < lo[axis] || level > hi[axis] {
                        continue;
                    }
                    let mut a = b.min;
                    a[axis] = level;
                    let mut c = b.max;
                    c[axis] = level;
                    let mut b = a;
                    b[u] = c[u];
                    let mut d = a;
                    d[v] = c[v];
                    face([a, b, c]);
                    face([a, c, d]);
                }
            }
        }
    }
}

mod landing;

fn intersect(v: [Vec3; 3], half: Vec3, frame: Mat3, out: &mut Contacts) {
    let edges = [v[1] - v[0], v[2] - v[1], v[0] - v[2]];
    let Some(mut normal) = edges[0].cross(-edges[2]).try_normalize() else {
        return;
    };
    if normal.dot(v[0]) > 0. {
        normal = -normal;
    }
    let mut depth = half.dot(normal.abs()) + normal.dot(v[0]);
    if depth < -SKIN {
        return;
    }
    // A convex triangle clipped by six planes gains at most six vertices.
    let mut poly = [Vec3::ZERO; 9];
    let mut next = poly;
    poly[..3].copy_from_slice(&v);
    let mut n = 3;
    for axis in 0..3 {
        for sign in [-1., 1.] {
            let distance = |p: Vec3| sign * p[axis] - (half[axis] + SKIN);
            let mut a = poly[n - 1];
            let mut da = distance(a);
            let mut count = 0;
            for &b in &poly[..n] {
                let db = distance(b);
                if (da < 0. && db > 0.) || (da > 0. && db < 0.) {
                    next[count] = a.lerp(b, da / (da - db));
                    count += 1;
                }
                if db <= 0. {
                    next[count] = b;
                    count += 1;
                }
                a = b;
                da = db;
            }
            if count == 0 {
                return;
            }
            std::mem::swap(&mut poly, &mut next);
            n = count;
        }
    }
    // Minimum translation along a face or edge axis. Prefer the actual
    // surface normal in a tie (a diagonal between flat triangles is no lip).
    let mut consider = |axis: Vec3| {
        let [a, b, c] = v.map(|p| p.dot(axis));
        let min = a.min(b).min(c);
        let max = a.max(b).max(c);
        let d = half.dot(axis.abs()) + max.min(-min);
        if d + SKIN < depth {
            depth = d;
            normal = if max < -min { axis } else { -axis };
        }
    };
    for axis in Vec3::AXES {
        consider(axis);
        for edge in edges {
            if let Some(cross) = edge.cross(axis).try_normalize() {
                consider(cross);
            }
        }
    }
    if depth < -SKIN {
        return;
    }
    let world_normal = frame * normal;
    for &p in &poly[..n] {
        out.add(Contact {
            arm: frame * p,
            normal: world_normal,
            depth: depth.max(0.),
            impulse: Vec3::ZERO,
        });
    }
}
