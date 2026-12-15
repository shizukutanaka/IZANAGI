//! Picking on static indexed triangles. Build once, then cast in mesh-local
//! coordinates. The original triangle index identifies the object or material,
//! and the weights interpolate its vertex attributes.
//!
//! ```
//! use izanagi::{picking::MeshPicker, Vec3};
//! let points = [Vec3::ZERO, Vec3::X, Vec3::Y];
//! let picker = MeshPicker::new(&points, &[[0, 1, 2]]).unwrap();
//! let hit = picker.cast(Vec3::new(0.25, 0.5, 2.0), -Vec3::Z, 3.0).unwrap();
//! assert_eq!(hit.barycentric, [0.25, 0.25, 0.5]);
//! assert_eq!(hit.t, 2.0);
//! ```

use crate::{Error, Result, Vec3};

const LEAF_SIZE: usize = 6;

/// Closest point selected on either side of a triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PickHit {
    /// Index in the original triangle slice.
    pub triangle: usize,
    /// Parameter in `origin + direction * t`. Distance for a unit direction.
    pub t: f32,
    /// Mesh-local point on the triangle.
    pub position: Vec3,
    /// Unit face normal following the original winding, even for back hits.
    pub normal: Vec3,
    /// Weights for the three corners in their original order.
    pub barycentric: [f32; 3],
}

/// Reusable spatial index borrowing the mesh without changing draw order.
pub struct MeshPicker<'a> {
    vertices: &'a [Vec3],
    triangles: &'a [[usize; 3]],
    order: Vec<usize>,
    nodes: Vec<Node>,
}

struct Node {
    lo: [f32; 3],
    hi: [f32; 3],
    contents: Contents,
}

enum Contents {
    Leaf(std::ops::Range<usize>),
    Branch(usize, usize),
}

impl<'a> MeshPicker<'a> {
    /// Rejects non-finite positions and out-of-range indices. Empty meshes
    /// are valid. Degenerate triangles cannot be picked.
    pub fn new(vertices: &'a [Vec3], triangles: &'a [[usize; 3]]) -> Result<Self> {
        if !vertices.iter().all(|&p| finite(p))
            || triangles.iter().flatten().any(|&i| i >= vertices.len())
        {
            return Err(Error::Config("invalid picking mesh vertex or index".into()));
        }
        let mut picker = Self {
            vertices,
            triangles,
            order: Vec::new(),
            nodes: Vec::new(),
        };
        // A single leaf needs neither a spatial index nor a heap allocation.
        if triangles.len() > LEAF_SIZE {
            picker.order.extend(0..triangles.len());
            picker.build(0, triangles.len());
        }
        Ok(picker)
    }

    fn build(&mut self, start: usize, end: usize) -> usize {
        let mut lo = [f32::INFINITY; 3];
        let mut hi = [f32::NEG_INFINITY; 3];
        for &index in &self.order[start..end] {
            for i in self.triangles[index] {
                let Vec3 { x, y, z } = self.vertices[i];
                for (axis, value) in [x, y, z].into_iter().enumerate() {
                    lo[axis] = lo[axis].min(value);
                    hi[axis] = hi[axis].max(value);
                }
            }
        }
        let node = self.nodes.len();
        self.nodes.push(Node {
            lo,
            hi,
            contents: Contents::Leaf(start..end),
        });
        let count = end - start;
        if count <= LEAF_SIZE {
            return node;
        }
        // Partition centroids across the longest axis without sorting.
        // Bound recursion depth even for identical or clustered triangles.
        let axis = dominant(sub(hi.map(f64::from), lo.map(f64::from)));
        let split = 1.5 * (f64::from(lo[axis]) + f64::from(hi[axis]));
        let mut mid = start;
        for i in start..end {
            let corners = self.triangles[self.order[i]];
            let sum: f64 = corners.iter().map(|&j| wide(self.vertices[j])[axis]).sum();
            if sum < split {
                self.order.swap(mid, i);
                mid += 1;
            }
        }
        if mid - start < count / 4 || end - mid < count / 4 {
            mid = start + count / 2;
        }
        let left = self.build(start, mid);
        let right = self.build(mid, end);
        self.nodes[node].contents = Contents::Branch(left, right);
        node
    }

    /// Cast over the closed interval `0..=max_t`, without normalizing the
    /// direction. For a segment from A to B, pass A, B − A and 1.
    /// Exact ties favor the lowest triangle index. Non-finite inputs, zero
    /// directions, negative limits and coplanar rays give no hit.
    /// Queries allocate no heap memory.
    #[inline]
    pub fn cast(&self, origin: Vec3, direction: Vec3, max_t: f32) -> Option<PickHit> {
        if !finite(origin)
            || !finite(direction)
            || direction == Vec3::ZERO
            || !max_t.is_finite()
            || max_t < 0.0
        {
            return None;
        }
        let mut ray = Ray::new(origin, direction, max_t);
        if let Some(root) = self.nodes.first() {
            ray.entry(root)?;
            self.visit(0, &mut ray);
        } else {
            for (index, triangle) in self.triangles.iter().enumerate() {
                ray.test(index, triangle.map(|i| self.vertices[i]));
            }
        }
        ray.hit
    }

    fn visit(&self, node: usize, ray: &mut Ray) {
        match &self.nodes[node].contents {
            Contents::Leaf(range) => {
                for &index in &self.order[range.clone()] {
                    ray.test(index, self.triangles[index].map(|i| self.vertices[i]));
                }
            }
            Contents::Branch(left, right) => {
                let (left, right) = (*left, *right);
                match (ray.entry(&self.nodes[left]), ray.entry(&self.nodes[right])) {
                    (Some(a), Some(b)) => {
                        let (first, second) = if a <= b { (left, right) } else { (right, left) };
                        self.visit(first, ray);
                        if a.max(b) <= ray.limit {
                            self.visit(second, ray);
                        }
                    }
                    (Some(_), None) => self.visit(left, ray),
                    (None, Some(_)) => self.visit(right, ray),
                    (None, None) => {}
                }
            }
        }
    }
}

fn finite(p: Vec3) -> bool {
    p.x.is_finite() && p.y.is_finite() && p.z.is_finite()
}

fn wide(p: Vec3) -> [f64; 3] {
    [p.x as f64, p.y as f64, p.z as f64]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn dominant(v: [f64; 3]) -> usize {
    let [x, y, z] = v.map(f64::abs);
    if x >= y && x >= z {
        0
    } else if y >= z {
        1
    } else {
        2
    }
}

struct Ray {
    origin: [f64; 3],
    direction: [f64; 3],
    axes: [usize; 3],
    limit: f64,
    hit: Option<PickHit>,
}

impl Ray {
    fn new(origin: Vec3, direction: Vec3, max_t: f32) -> Self {
        let d = wide(direction);
        let z = dominant(d);
        let x = (z + 1) % 3;
        let y = (z + 2) % 3;
        Self {
            origin: wide(origin),
            direction: d,
            axes: [x, y, z],
            limit: max_t as f64,
            hit: None,
        }
    }

    // Closed slabs keep shared edges and flat boxes pickable. Explicit
    // parallel handling avoids 0 * infinity for origins on a slab.
    fn entry(&self, node: &Node) -> Option<f64> {
        let mut near = 0.0_f64;
        let mut far = self.limit;
        for axis in 0..3 {
            let low = f64::from(node.lo[axis]) - self.origin[axis];
            let high = f64::from(node.hi[axis]) - self.origin[axis];
            let dir = self.direction[axis];
            if dir == 0.0 {
                if low > 0.0 || high < 0.0 {
                    return None;
                }
                continue;
            }
            let a = low / dir;
            let b = high / dir;
            near = near.max(a.min(b));
            far = far.min(a.max(b));
            if near > far {
                return None;
            }
        }
        Some(near)
    }

    fn test(&mut self, index: usize, points: [Vec3; 3]) {
        // Shear the ray onto its dominant axis. Neighbors evaluate a
        // shared edge with identical products in reverse order. Keep the
        // common scale d[z] so division cannot move a vertex off the ray.
        let [x, y, z] = self.axes;
        let d = self.direction;
        let vertices = points.map(wide);
        let [a, b, c] = vertices.map(|p| {
            let q = sub(p, self.origin);
            [q[x] * d[z] - d[x] * q[z], q[y] * d[z] - d[y] * q[z]]
        });
        let edge = |p: [f64; 2], q: [f64; 2]| p[0] * q[1] - p[1] * q[0];
        let weights = [edge(b, c), edge(c, a), edge(a, b)];
        if weights.iter().any(|&w| w < 0.0) && weights.iter().any(|&w| w > 0.0) {
            return;
        }
        let area = weights.iter().sum::<f64>();
        if area == 0.0 {
            return;
        }
        let [a, b, c] = vertices;
        let u = sub(b, a);
        let v = sub(c, a);
        let normal = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let denominator = dot(normal, self.direction);
        if denominator == 0.0 {
            return;
        }
        let t = dot(normal, sub(a, self.origin)) / denominator;
        if t < 0.0
            || t > self.limit
            || (t == self.limit && matches!(self.hit, Some(hit) if hit.triangle < index))
        {
            return;
        }
        let weights = weights.map(|w| w / area);
        let position = |i: usize| dot(weights, [a[i], b[i], c[i]]) as f32;
        let length = dot(normal, normal).sqrt();
        let [nx, ny, nz] = normal.map(|n| (n / length) as f32);
        self.limit = t;
        self.hit = Some(PickHit {
            triangle: index,
            t: t as f32,
            position: Vec3::new(position(0), position(1), position(2)),
            normal: Vec3::new(nx, ny, nz),
            barycentric: weights.map(|w| w as f32),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rng;

    #[test]
    fn invalid_geometry_and_rays_never_produce_hits() {
        let points = [Vec3::ZERO, Vec3::X, Vec3::Y];
        let bad = Vec3::new(f32::NAN, 0.0, 0.0);
        assert!(MeshPicker::new(&[bad], &[]).is_err());
        assert!(MeshPicker::new(&points, &[[1, 2, 3]]).is_err());
        for faces in [&[][..], &[[0, 0, 1]][..]] {
            let mesh = MeshPicker::new(&points, faces).unwrap();
            assert!(mesh.cast(Vec3::Z, -Vec3::Z, 2.0).is_none());
        }
        let mesh = MeshPicker::new(&points, &[[0, 1, 2]]).unwrap();
        for (origin, dir, t) in [
            (bad, -Vec3::Z, 1.0),
            (Vec3::Z, bad, 1.0),
            (Vec3::ZERO, Vec3::ZERO, 1.0),
            (Vec3::ZERO, Vec3::X, 1.0),
            (Vec3::Z, Vec3::Z, 1.0),
            (Vec3::Z, -Vec3::Z, -1.0),
            (Vec3::Z, -Vec3::Z, f32::INFINITY),
            (Vec3::Z, -Vec3::Z, f32::NAN),
            (Vec3::Z + Vec3::X + Vec3::Y, -Vec3::Z, 2.0),
        ] {
            assert!(mesh.cast(origin, dir, t).is_none());
        }
    }

    #[test]
    fn shared_edges_vertices_and_zero_length_interval_are_inclusive() {
        let points = [Vec3::ZERO, Vec3::X, Vec3::Y, Vec3::X + Vec3::Y];
        // Identical bounds force the balanced fallback. Both windings and
        // both sides of a seam can participate in an exact tie.
        let faces = [[0, 1, 2], [1, 2, 3]].repeat(64);
        let mesh = MeshPicker::new(&points, &faces).unwrap();
        for position in [points[1], points[2], points[3] * 0.5] {
            for dir in [Vec3::Z, -Vec3::Z] {
                let hit = mesh.cast(position, dir, 0.0).unwrap();
                assert_eq!(hit.triangle, 0);
                assert_eq!(hit.normal, Vec3::Z);
                assert_eq!(hit.position, position);
            }
        }
        let back = mesh.cast(points[3] - Vec3::Z, Vec3::Z, 1.0).unwrap();
        assert_eq!(back.triangle, 1);
        assert_eq!(back.normal, -Vec3::Z);
    }

    #[test]
    fn oblique_segments_include_their_endpoint_at_a_vertex() {
        let points = [Vec3::ZERO, Vec3::X, Vec3::Y];
        let mesh = MeshPicker::new(&points, &[[0, 1, 2]]).unwrap();
        for origin in [Vec3::new(-25.0, -25.0, 7.0), Vec3::new(7.0, 25.0, -25.0)] {
            let hit = mesh.cast(origin, -origin, 1.0).unwrap();
            assert_eq!(hit.t, 1.0);
            assert_eq!(hit.barycentric, [1.0, 0.0, 0.0]);
        }
    }

    #[test]
    fn tiny_and_huge_faces_have_unit_normals() {
        for scale in [1.0e-30, 1.0e30] {
            let points = [Vec3::ZERO, Vec3::Y * scale, Vec3::Z * scale];
            let mesh = MeshPicker::new(&points, &[[0, 1, 2]]).unwrap();
            let hit = mesh
                .cast(Vec3::new(-1.0, 0.25, 0.25) * scale, Vec3::X * scale, 1.0)
                .unwrap();
            assert_eq!(hit.normal, Vec3::X);
            assert_eq!(hit.t, 1.0);
            assert_eq!(hit.barycentric, [0.5, 0.25, 0.25]);
        }
    }

    #[test]
    fn accelerated_cast_matches_exhaustive_scan_from_inside_and_outside() {
        let mut rng = Rng::new(91);
        let mut point =
            || Vec3::new(rng.range(-8.0, 8.0), rng.range(-8.0, 8.0), rng.range(-8.0, 8.0));
        let vertices: Vec<_> = (0..300).map(|_| point()).collect();
        let faces: Vec<_> = (0..100).map(|i| [3 * i, 3 * i + 1, 3 * i + 2]).collect();
        let mesh = MeshPicker::new(&vertices, &faces).unwrap();
        let mut hits = 0;
        for i in 0..1024 {
            let origin = point() * if i % 2 == 0 { 0.5 } else { 2.0 };
            let direction = point();
            let mut scan = Ray::new(origin, direction, 2.0);
            for (index, face) in faces.iter().enumerate() {
                scan.test(index, face.map(|i| vertices[i]));
            }
            let hit = mesh.cast(origin, direction, 2.0);
            assert_eq!(hit, scan.hit);
            if let Some(hit) = hit {
                hits += 1;
                assert!((hit.position - (origin + direction * hit.t)).len() < 1.0e-5);
                assert!((hit.normal.len() - 1.0).abs() < 1.0e-6);
            }
        }
        assert!((100..900).contains(&hits));
    }
}
