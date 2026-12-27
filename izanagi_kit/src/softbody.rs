//! Neural surrogate soft-body physics in deterministic Q16.16.
//!
//! [`crate::verlet`] models rigid distance links. A soft body needs links that
//! change length: muscles contract and relax under a controller. This module
//! keeps the same Jakobsen Verlet/relaxation core, gives every link a
//! stiffness and an actuated rest length, and connects it to [`crate::neural`]
//! as a closed-loop controller.
//!
//! The sensor layout is fixed and part of the replay contract:
//!
//! 1. centroid `(x, y)`,
//! 2. mean implicit velocity `(vx, vy)` for one tick,
//! 3. one strain per muscle in insertion order, `(len − rest) / rest`.
//!
//! [`SoftBody::actuate`] therefore expects a network with `4 + muscle_count`
//! inputs and exactly `muscle_count` outputs. Contact-aware control is opt-in:
//! [`SoftBody::sense_with_contacts`] inserts contact fraction and mean contact
//! normal before the strains, so [`SoftBody::actuate_with_contacts`] expects
//! `7 + muscle_count` inputs while the original contract remains unchanged.
//! Distributed tactile control is a further opt-in:
//! [`SoftBody::sense_with_muscle_contacts`] keeps those first seven global
//! values and then stores four values per muscle in insertion order — passive
//! strain, endpoint contact fraction, and endpoint mean contact normal x/y —
//! for a `(7 + 4 × muscle_count)`-input controller.
//! Each output is clamped to
//! `[-1, 1]`; positive values contract the muscle and negative values relax
//! it. Actuation itself changes no positions — it only changes the target rest
//! length used by the next [`SoftBody::step`]. That separation keeps sensing,
//! control and integration inspectable and hashable. Static [`CollisionPlane`]
//! half-spaces project particles out of floors, walls and slopes, while
//! [`CollisionCircle`] covers solid disks and [`CollisionCapsule`] covers
//! finite rods and rounded platforms. Mixed environments can be supplied as
//! [`CollisionShape`] slices. Colliders remove inward normal
//! velocity and apply deterministic tangential friction; they are inputs to
//! the step methods rather than hidden world state.
//!
//! Everything is integer math over [`Fixed`]: muscle order is insertion order,
//! relaxation order is fixed, and [`SoftBody`] implements [`DetHash`], so a
//! closed-loop body can participate in the same replay traces as the rest of
//! the kit.
//!
//! ```
//! use izanagi_kit::fixed::Fixed;
//! use izanagi_kit::neural::{Activation, Layer, Network};
//! use izanagi_kit::softbody::SoftBody;
//! use izanagi_kit::vec::Vec2;
//!
//! let mut body = SoftBody::new(&[
//!     Vec2::new(Fixed::ZERO, Fixed::ZERO),
//!     Vec2::new(Fixed::from_int(4), Fixed::ZERO),
//! ]);
//! body.add_muscle(0, 1, Fixed::from_int(4));
//!
//! // Constant positive contraction: weights zero, bias one, tanh output.
//! let layer = Layer::new(
//!     5,
//!     1,
//!     &[Fixed::ZERO; 5],
//!     &[Fixed::ONE],
//!     Activation::Tanh,
//! )
//! .expect("valid layer");
//! let net = Network::new(5, vec![layer]).expect("valid network");
//! assert!(body.step_with_policy(&net, Vec2::ZERO, Fixed::from_ratio(9, 10), 4));
//! ```

use crate::fixed::Fixed;
use crate::neural::Network;
use crate::vec::Vec2;
use crate::world_hash::{DetHash, Fnv1a};

// Contact sensing uses one Q16.16 quantum of tolerance. Collision projection
// is exact for axis-aligned planes and within rounding error for normalized
// slope or curved-surface normals; one quantum is the smallest deterministic
// tolerance that accounts for that representation error without becoming a
// gameplay tuning parameter.
const CONTACT_TOLERANCE: Fixed = Fixed::from_raw(1);

/// A static half-plane collider for soft-body particles.
///
/// `normal` points into the free (non-solid) side and is normalized at
/// construction. A particle is projected out whenever its signed distance to
/// the plane becomes negative. Collision response is intentionally inelastic:
/// inward normal velocity is removed, while tangential velocity is scaled by
/// `1 − friction`. Plane iteration order is the input slice order, so compound
/// environments remain replay-deterministic.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollisionPlane {
    point: Vec2,
    normal: Vec2,
    friction: Fixed,
}

impl CollisionPlane {
    /// Construct a plane, or return `None` for a zero normal. `friction` is
    /// clamped to `[0, 1]`, where zero is frictionless and one removes all
    /// tangential velocity on contact.
    pub fn new(point: Vec2, normal: Vec2, friction: Fixed) -> Option<CollisionPlane> {
        let normal = normal.normalize()?;
        Some(CollisionPlane {
            point,
            normal,
            friction: friction.clamp(Fixed::ZERO, Fixed::ONE),
        })
    }

    /// One point on the plane.
    pub fn point(&self) -> Vec2 {
        self.point
    }

    /// Unit normal pointing into free space.
    pub fn normal(&self) -> Vec2 {
        self.normal
    }

    /// Tangential velocity fraction removed on contact, in `[0, 1]`.
    pub fn friction(&self) -> Fixed {
        self.friction
    }
}

impl DetHash for CollisionPlane {
    fn det_hash(&self, h: &mut Fnv1a) {
        self.point.det_hash(h);
        self.normal.det_hash(h);
        self.friction.det_hash(h);
    }
}

/// A static solid circular collider for soft-body particles.
///
/// The circle's outward radial direction is free space. Penetrating particles
/// are projected radially outward, inward normal velocity is removed, and
/// tangential velocity is scaled by `1 − friction`. A particle exactly at the
/// center has no geometrically unique escape direction; the deterministic
/// fallback is `+x`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollisionCircle {
    center: Vec2,
    radius: Fixed,
    friction: Fixed,
}

impl CollisionCircle {
    /// Construct a circle, or return `None` for a non-positive radius.
    /// `friction` is clamped to `[0, 1]`.
    pub fn new(center: Vec2, radius: Fixed, friction: Fixed) -> Option<CollisionCircle> {
        if radius <= Fixed::ZERO {
            return None;
        }
        Some(CollisionCircle {
            center,
            radius,
            friction: friction.clamp(Fixed::ZERO, Fixed::ONE),
        })
    }

    /// Circle center.
    pub fn center(&self) -> Vec2 {
        self.center
    }

    /// Solid radius.
    pub fn radius(&self) -> Fixed {
        self.radius
    }

    /// Tangential velocity fraction removed on contact, in `[0, 1]`.
    pub fn friction(&self) -> Fixed {
        self.friction
    }
}

impl DetHash for CollisionCircle {
    fn det_hash(&self, h: &mut Fnv1a) {
        self.center.det_hash(h);
        self.radius.det_hash(h);
        self.friction.det_hash(h);
    }
}

/// A static solid capsule collider for soft-body particles.
///
/// The capsule is the swept disk of radius `radius` along the segment from
/// endpoint `a` to endpoint `b`. Its outward direction from the closest point
/// on that center segment is free space. Penetrating particles are projected
/// along that direction, inward normal velocity is removed, and tangential
/// velocity is scaled by `1 − friction`. Coincident endpoints are allowed and
/// behave like a disk; when the contact direction is geometrically degenerate,
/// the deterministic fallback is `+x`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollisionCapsule {
    a: Vec2,
    b: Vec2,
    radius: Fixed,
    friction: Fixed,
}

impl CollisionCapsule {
    /// Construct a capsule, or return `None` for a non-positive radius.
    /// `friction` is clamped to `[0, 1]`.
    pub fn new(a: Vec2, b: Vec2, radius: Fixed, friction: Fixed) -> Option<CollisionCapsule> {
        if radius <= Fixed::ZERO {
            return None;
        }
        Some(CollisionCapsule {
            a,
            b,
            radius,
            friction: friction.clamp(Fixed::ZERO, Fixed::ONE),
        })
    }

    /// First center-segment endpoint.
    pub fn a(&self) -> Vec2 {
        self.a
    }

    /// Second center-segment endpoint.
    pub fn b(&self) -> Vec2 {
        self.b
    }

    /// Swept solid radius around the center segment.
    pub fn radius(&self) -> Fixed {
        self.radius
    }

    /// Tangential velocity fraction removed on contact, in `[0, 1]`.
    pub fn friction(&self) -> Fixed {
        self.friction
    }
}

impl DetHash for CollisionCapsule {
    fn det_hash(&self, h: &mut Fnv1a) {
        self.a.det_hash(h);
        self.b.det_hash(h);
        self.radius.det_hash(h);
        self.friction.det_hash(h);
    }
}

/// A static collision shape in a mixed soft-body environment.
///
/// Shape iteration order is the input slice order, so compound environments
/// remain replay-deterministic. Existing plane-only APIs remain available;
/// shape APIs accept planes, circles, capsules, or a mixture of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CollisionShape {
    /// Static half-space such as a floor, wall or slope.
    Plane(CollisionPlane),
    /// Static solid disk such as a post, rock or rounded obstacle.
    Circle(CollisionCircle),
    /// Static solid swept disk such as a finite rod or rounded platform.
    Capsule(CollisionCapsule),
}

impl CollisionShape {
    fn always_penetrates(self) -> bool {
        let radius = match self {
            Self::Plane(_) => return false,
            Self::Circle(c) => c.radius,
            Self::Capsule(c) => c.radius,
        };
        !ContactKind::Penetration.outside(Fixed::MAX, radius)
    }
}

impl From<CollisionPlane> for CollisionShape {
    fn from(plane: CollisionPlane) -> CollisionShape {
        CollisionShape::Plane(plane)
    }
}

impl From<CollisionCircle> for CollisionShape {
    fn from(circle: CollisionCircle) -> CollisionShape {
        CollisionShape::Circle(circle)
    }
}

impl From<CollisionCapsule> for CollisionShape {
    fn from(capsule: CollisionCapsule) -> CollisionShape {
        CollisionShape::Capsule(capsule)
    }
}

impl DetHash for CollisionShape {
    fn det_hash(&self, h: &mut Fnv1a) {
        match self {
            CollisionShape::Plane(plane) => {
                h.write_u8(0);
                plane.det_hash(h);
            }
            CollisionShape::Circle(circle) => {
                h.write_u8(1);
                circle.det_hash(h);
            }
            CollisionShape::Capsule(capsule) => {
                h.write_u8(2);
                capsule.det_hash(h);
            }
        }
    }
}

/// One actuated distance constraint between two particles.
///
/// `rest` is the passive rest length. `actuation` is clamped to `[-1, 1]`
/// where it is applied; positive actuation contracts the muscle and negative
/// actuation relaxes it. `actuation_scale` is the maximum fractional change:
/// with scale `1/4`, output `1` targets `3/4 · rest` and output `-1` targets
/// `5/4 · rest`. `stiffness` scales every positional correction and is
/// normally in `[0, 1]`, where `1` is a rigid PBD link and smaller values are
/// softer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Muscle {
    /// First particle index.
    pub a: usize,
    /// Second particle index.
    pub b: usize,
    /// Passive rest length.
    pub rest: Fixed,
    /// Positional-correction scale, normally `[0, 1]`.
    pub stiffness: Fixed,
    /// Controller output in `[-1, 1]`; positive contracts.
    pub actuation: Fixed,
    /// Maximum fractional rest-length change at full actuation.
    pub actuation_scale: Fixed,
}

impl Muscle {
    /// A muscle with unit stiffness and up to one-quarter rest-length travel.
    pub fn new(a: usize, b: usize, rest: Fixed) -> Muscle {
        Muscle {
            a,
            b,
            rest,
            stiffness: Fixed::ONE,
            actuation: Fixed::ZERO,
            actuation_scale: Fixed::from_ratio(1, 4),
        }
    }

    /// Set stiffness and actuation travel fluently.
    pub fn with_response(mut self, stiffness: Fixed, actuation_scale: Fixed) -> Muscle {
        self.stiffness = stiffness;
        self.actuation_scale = actuation_scale;
        self
    }

    /// Endpoints as `(a, b)`.
    pub fn endpoints(&self) -> (usize, usize) {
        (self.a, self.b)
    }

    /// Rest length after the current actuation. Positive actuation contracts,
    /// negative actuation relaxes; the result never falls below zero.
    pub fn actuated_rest(&self) -> Fixed {
        let amount = self
            .actuation
            .clamp(Fixed::from_int(-1), Fixed::ONE)
            .mul(self.actuation_scale);
        self.rest.mul(Fixed::ONE - amount).max(Fixed::ZERO)
    }

    /// Current fractional actuation after clamping.
    pub fn clamped_actuation(&self) -> Fixed {
        self.actuation.clamp(Fixed::from_int(-1), Fixed::ONE)
    }
}

impl DetHash for Muscle {
    fn det_hash(&self, h: &mut Fnv1a) {
        h.write_u64(self.a as u64);
        h.write_u64(self.b as u64);
        self.rest.det_hash(h);
        self.stiffness.det_hash(h);
        self.actuation.det_hash(h);
        self.actuation_scale.det_hash(h);
    }
}

// Keep raw sums until the final division: a particle touching several
// shapes counts once for the fraction but once per hit for the normal.
#[derive(Clone, Copy, Default)]
struct ParticleContacts {
    normal_x: i128,
    normal_y: i128,
    touches: i128,
}

impl ParticleContacts {
    fn add(&mut self, normal: Vec2) {
        self.normal_x += normal.x.raw() as i128;
        self.normal_y += normal.y.raw() as i128;
        self.touches += 1;
    }

    fn at(pos: Vec2, shapes: &[CollisionShape]) -> Self {
        let mut hits = Self::default();
        for &shape in shapes {
            if let Some((_, normal)) = tactile_contact(shape, pos) {
                hits.add(normal);
            }
        }
        hits
    }

    fn global(points: &[Vec2], shapes: &[CollisionShape]) -> Option<(Fixed, Vec2)> {
        if shapes.is_empty() {
            return None;
        }
        // A single particle has no query setup to share, and planes have
        // no radial geometry to prepare.
        if points.len() < 2 || shapes.iter().all(|s| matches!(s, CollisionShape::Plane(_))) {
            return Self::summarize(points.iter().map(|&pos| Self::at(pos, shapes)));
        }
        // The global fraction needs one bit per particle, but every hit
        // contributes to the normal. Batch the bits without a heap buffer.
        let mut total = Self::default();
        let mut contacting = 0;
        for batch in points.chunks(u64::BITS as usize) {
            let bounds = ParticleBounds::new(batch)?;
            let mut touched = 0_u64;
            Self::scan(batch, shapes, bounds, |i, normal| {
                touched |= 1 << i;
                total.add(normal);
            });
            contacting += i128::from(touched.count_ones());
        }
        total.finish(contacting, points.len() as i128)
    }

    fn distributed(points: &[Vec2], shapes: &[CollisionShape]) -> Vec<Self> {
        if shapes.is_empty() {
            return Vec::new();
        }
        let Some(bounds) = ParticleBounds::for_shapes(points, shapes.len()) else {
            return points.iter().map(|&pos| Self::at(pos, shapes)).collect();
        };
        let mut contacts = Vec::new();
        Self::scan(points, shapes, bounds, |i, normal| {
            if contacts.is_empty() {
                contacts.resize(points.len(), Self::default());
            }
            contacts[i].add(normal);
        });
        contacts
    }

    fn scan(
        points: &[Vec2],
        shapes: &[CollisionShape],
        bounds: ParticleBounds,
        mut hit: impl FnMut(usize, Vec2),
    ) {
        // Each particle still sees shapes in input order. Unlike collision
        // response, sensing never moves particles, including pinned ones.
        let kind = ContactKind::Tactile;
        for &shape in shapes {
            match shape {
                // Even a saturated squared distance is within touch tolerance.
                // Skip rejection, but still count each particle's own normal.
                CollisionShape::Circle(c) if !kind.outside(Fixed::MAX, c.radius) => {
                    Self::touch_all(points, &mut hit, c.radius, |pos| Some(pos - c.center))
                }
                CollisionShape::Capsule(c) if !kind.outside(Fixed::MAX, c.radius) => {
                    let project = capsule_projection::<false>(c, kind);
                    Self::touch_all(points, &mut hit, c.radius, |pos| Some(pos - project(pos)?))
                }
                _ if bounds.excludes(&shape, kind) => continue,
                CollisionShape::Plane(_) => {
                    Self::accumulate(points, &mut hit, |pos| tactile_contact(shape, pos))
                }
                CollisionShape::Circle(c) => {
                    Self::accumulate(points, &mut hit, circle_query(c, kind))
                }
                CollisionShape::Capsule(c) => {
                    Self::accumulate(points, &mut hit, capsule_query(c, kind))
                }
            }
        }
    }

    #[inline(always)]
    fn touch_all(
        points: &[Vec2],
        hit: &mut impl FnMut(usize, Vec2),
        radius: Fixed,
        offset: impl Fn(Vec2) -> Option<Vec2>,
    ) {
        for (i, &pos) in points.iter().enumerate() {
            if let Some(delta) = offset(pos) {
                let squared = delta.len_sq();
                let normal = if squared == Fixed::MAX {
                    radial_normal(delta, Fixed::MAX.sqrt())
                } else {
                    radial_geometry(delta, radius, squared).1
                };
                hit(i, normal);
            }
        }
    }

    fn accumulate(
        points: &[Vec2],
        hit: &mut impl FnMut(usize, Vec2),
        contact: impl Fn(Vec2) -> Option<(Fixed, Vec2)>,
    ) {
        for (i, &pos) in points.iter().enumerate() {
            if let Some((_, normal)) = contact(pos) {
                hit(i, normal);
            }
        }
    }

    fn summarize(particles: impl IntoIterator<Item = Self>) -> Option<(Fixed, Vec2)> {
        let mut count = 0_i128;
        let mut contacting = 0_i128;
        let mut total = Self::default();
        for hits in particles {
            count += 1;
            if hits.touches != 0 {
                contacting += 1;
                total.normal_x += hits.normal_x;
                total.normal_y += hits.normal_y;
                total.touches += hits.touches;
            }
        }
        total.finish(contacting, count)
    }

    fn finish(self, contacting: i128, count: i128) -> Option<(Fixed, Vec2)> {
        if self.touches == 0 {
            return None;
        }
        let fraction = Fixed::from_raw((contacting * Fixed::ONE.raw() as i128 / count) as i32);
        // Each hit contributes one i32 per axis, so up to u32::MAX hits
        // fit in i64 even if every component is i32::MIN.
        let mean = |sum: i128| {
            let raw = if self.touches <= u32::MAX as i128 {
                (sum as i64 / self.touches as i64) as i32
            } else {
                (sum / self.touches) as i32
            };
            Fixed::from_raw(raw)
        };
        Some((
            fraction,
            Vec2::new(mean(self.normal_x), mean(self.normal_y)),
        ))
    }
}

/// A closed-loop deformable body: particles with implicit Verlet velocity,
/// pin flags, and ordered muscles.
#[derive(Clone, Debug, PartialEq)]
pub struct SoftBody {
    pos: Vec<Vec2>,
    prev: Vec<Vec2>,
    pinned: Vec<bool>,
    muscles: Vec<Muscle>,
}

const OFFSET_CAPACITY: usize = u8::MAX as usize + 1;

impl SoftBody {
    /// Particles at rest (`previous == current`) and no muscles.
    pub fn new(points: &[Vec2]) -> SoftBody {
        SoftBody {
            pos: points.to_vec(),
            prev: points.to_vec(),
            pinned: vec![false; points.len()],
            muscles: Vec::new(),
        }
    }

    /// A rectangular grid with structural and shear muscles.
    ///
    /// Columns increase x and rows increase y. Structural links connect right
    /// and downward neighbours; both diagonals of every cell are linked so the
    /// grid resists shear instead of collapsing into a rope lattice. Empty
    /// dimensions produce an empty body.
    pub fn grid(cols: usize, rows: usize, spacing: Fixed) -> SoftBody {
        let mut points = Vec::with_capacity(cols.saturating_mul(rows));
        for y in 0..rows {
            for x in 0..cols {
                points.push(Vec2::new(grid_coord(x, spacing), grid_coord(y, spacing)));
            }
        }
        let mut body = SoftBody::new(&points);
        let rest = |a: usize, b: usize| (points[b] - points[a]).len();
        for y in 0..rows {
            for x in 0..cols {
                let here = y * cols + x;
                if x + 1 < cols {
                    body.add_muscle(here, here + 1, rest(here, here + 1));
                }
                if y + 1 < rows {
                    body.add_muscle(here, here + cols, rest(here, here + cols));
                }
                if x + 1 < cols && y + 1 < rows {
                    body.add_muscle(here, here + cols + 1, rest(here, here + cols + 1));
                    body.add_muscle(here + 1, here + cols, rest(here + 1, here + cols));
                }
            }
        }
        body
    }

    /// Number of particles.
    pub fn particle_count(&self) -> usize {
        self.pos.len()
    }

    /// Number of muscles.
    pub fn muscle_count(&self) -> usize {
        self.muscles.len()
    }

    /// True when the body has no particles.
    pub fn is_empty(&self) -> bool {
        self.pos.is_empty()
    }

    /// Current particle positions in insertion order.
    pub fn positions(&self) -> &[Vec2] {
        &self.pos
    }

    /// Muscles in insertion order. Their order is part of the deterministic
    /// relaxation trace.
    pub fn muscles(&self) -> &[Muscle] {
        &self.muscles
    }

    /// Mutable muscle access for gameplay parameters. Endpoints should not be
    /// rewritten to out-of-range particles; invalid muscles are skipped by the
    /// solver rather than allowed to panic.
    pub fn muscles_mut(&mut self) -> &mut [Muscle] {
        &mut self.muscles
    }

    /// Implicit one-tick velocity (`pos − prev`) of a particle.
    pub fn velocity(&self, index: usize) -> Option<Vec2> {
        if index >= self.pos.len() {
            return None;
        }
        Some(self.pos[index] - self.prev[index])
    }

    /// Centroid of all particles, or zero for an empty body.
    pub fn center(&self) -> Vec2 {
        mean_vec(self.pos.iter().copied())
    }

    /// Mean implicit one-tick velocity over all particles, or zero when empty.
    pub fn mean_velocity(&self) -> Vec2 {
        mean_vec(
            self.pos
                .iter()
                .zip(&self.prev)
                .map(|(&pos, &prev)| pos - prev),
        )
    }

    /// Add a muscle between two distinct in-range particles. Returns `false`
    /// without changing the body when the endpoints are invalid or the rest
    /// length is negative.
    pub fn add_muscle(&mut self, a: usize, b: usize, rest: Fixed) -> bool {
        if a == b || a >= self.pos.len() || b >= self.pos.len() || rest < Fixed::ZERO {
            return false;
        }
        self.muscles.push(Muscle::new(a, b, rest));
        true
    }

    /// Add a fully specified muscle. Returns `false` for invalid endpoints or
    /// a negative rest length.
    pub fn add_muscle_config(&mut self, muscle: Muscle) -> bool {
        if muscle.a == muscle.b
            || muscle.a >= self.pos.len()
            || muscle.b >= self.pos.len()
            || muscle.rest < Fixed::ZERO
        {
            return false;
        }
        self.muscles.push(muscle);
        true
    }

    /// Pin a particle in place. Out-of-range indices are ignored.
    pub fn pin(&mut self, index: usize) {
        if index < self.pinned.len() {
            self.pinned[index] = true;
        }
    }

    /// Release a pinned particle. Out-of-range indices are ignored.
    pub fn unpin(&mut self, index: usize) {
        if index < self.pinned.len() {
            self.pinned[index] = false;
        }
    }

    /// Whether a particle is pinned.
    pub fn is_pinned(&self, index: usize) -> bool {
        index < self.pinned.len() && self.pinned[index]
    }

    /// Teleport a particle and clear its implicit velocity.
    pub fn set_position(&mut self, index: usize, position: Vec2) {
        if index < self.pos.len() {
            self.pos[index] = position;
            self.prev[index] = position;
        }
    }

    /// Fixed-width sensor vector consumed by a neural policy: centroid x/y,
    /// mean velocity x/y, then one passive strain per muscle.
    pub fn sense(&self) -> Vec<Fixed> {
        let mut out = self.sensor_prefix(4 + self.muscles.len());
        for muscle in &self.muscles {
            out.push(self.strain(muscle));
        }
        out
    }

    /// Contact-aware fixed-width sensor vector: centroid x/y, mean velocity
    /// x/y, contacting-particle fraction, mean contact normal x/y, then one
    /// passive strain per muscle. The width is `7 + muscle_count`.
    ///
    /// A particle counts as touching a plane when its signed distance is at
    /// most one Q16.16 quantum above the plane; deeper penetration also
    /// counts. The normal is the arithmetic mean of plane normals over all
    /// particle-plane touches, or zero when there is no contact. This is a
    /// pure function of the current positions and the supplied planes, so it
    /// adds no hidden state to replay.
    pub fn sense_with_contacts(&self, planes: &[CollisionPlane]) -> Vec<Fixed> {
        let (contact_fraction, contact_normal) = self.contact_summary(planes);
        self.contact_sensor_vec(contact_fraction, contact_normal)
    }

    /// Contact-aware sensor vector for mixed collision shapes, using the same
    /// `(7 + muscle_count)` layout as [`SoftBody::sense_with_contacts`].
    /// Plane contacts use the plane normal; circle and capsule contacts use the
    /// outward contact normal at the touching particle.
    pub fn sense_with_shapes(&self, shapes: &[CollisionShape]) -> Vec<Fixed> {
        let (contact_fraction, contact_normal) =
            ParticleContacts::global(&self.pos, shapes).unwrap_or_default();
        self.contact_sensor_vec(contact_fraction, contact_normal)
    }

    /// Distributed tactile sensor vector for mixed collision shapes. The first
    /// seven values match [`SoftBody::sense_with_shapes`]; then each muscle in
    /// insertion order contributes four values: passive strain, endpoint
    /// contact fraction (`0`, `1/2`, or `1`), and mean endpoint contact normal
    /// x/y. The width is `7 + 4 × muscle_count`.
    ///
    /// This local layout lets one policy output distinguish which part of the
    /// body is touching instead of receiving only a body-wide contact summary.
    /// It remains a pure function of current positions and supplied shapes.
    pub fn sense_with_muscle_contacts(&self, shapes: &[CollisionShape]) -> Vec<Fixed> {
        if self.muscles.is_empty() {
            return self.sense_with_shapes(shapes);
        }
        let contacts = ParticleContacts::distributed(&self.pos, shapes);
        let mut out = self.sensor_prefix(7 + 4 * self.muscles.len());
        // A nonzero contact fraction can round to zero on a large body.
        let Some((contact_fraction, contact_normal)) =
            ParticleContacts::summarize(contacts.iter().copied())
        else {
            out.extend_from_slice(&[Fixed::ZERO; 3]);
            for muscle in &self.muscles {
                out.extend_from_slice(&[
                    self.strain(muscle),
                    Fixed::ZERO,
                    Fixed::ZERO,
                    Fixed::ZERO,
                ]);
            }
            return out;
        };
        out.extend_from_slice(&[contact_fraction, contact_normal.x, contact_normal.y]);
        for muscle in &self.muscles {
            let endpoints =
                [muscle.a, muscle.b].map(|i| contacts.get(i).copied().unwrap_or_default());
            let (local_fraction, local_normal) =
                ParticleContacts::summarize(endpoints).unwrap_or_default();
            out.extend_from_slice(&[
                self.strain(muscle),
                local_fraction,
                local_normal.x,
                local_normal.y,
            ]);
        }
        out
    }

    /// Evaluate a neural controller and write its outputs into muscle
    /// actuation. Returns `false` and changes nothing when the network shape
    /// is not `(4 + muscle_count) inputs → muscle_count outputs`.
    pub fn actuate(&mut self, network: &Network) -> bool {
        if network.input_width() != 4 + self.muscles.len()
            || network.output_width() != self.muscles.len()
        {
            return false;
        }
        let inputs = self.sense();
        self.actuate_from_inputs(network, &inputs)
    }

    /// Evaluate a contact-aware neural controller and write its outputs into
    /// muscle actuation. Returns `false` and changes nothing when the network
    /// shape is not `(7 + muscle_count) inputs → muscle_count outputs`.
    pub fn actuate_with_contacts(&mut self, network: &Network, planes: &[CollisionPlane]) -> bool {
        if network.input_width() != 7 + self.muscles.len()
            || network.output_width() != self.muscles.len()
        {
            return false;
        }
        let inputs = self.sense_with_contacts(planes);
        self.actuate_from_inputs(network, &inputs)
    }

    /// Evaluate a contact-aware neural controller against mixed collision
    /// shapes. Returns `false` and changes nothing when the network shape is
    /// not `(7 + muscle_count) inputs → muscle_count outputs`.
    pub fn actuate_with_shapes(&mut self, network: &Network, shapes: &[CollisionShape]) -> bool {
        if network.input_width() != 7 + self.muscles.len()
            || network.output_width() != self.muscles.len()
        {
            return false;
        }
        let inputs = self.sense_with_shapes(shapes);
        self.actuate_from_inputs(network, &inputs)
    }

    /// Evaluate a distributed-tactile neural controller and write its outputs
    /// into muscle actuation. Returns `false` and changes nothing when the
    /// network shape is not `(7 + 4 × muscle_count) inputs → muscle_count
    /// outputs`.
    pub fn actuate_with_muscle_contacts(
        &mut self,
        network: &Network,
        shapes: &[CollisionShape],
    ) -> bool {
        if network.input_width() != 7 + 4 * self.muscles.len()
            || network.output_width() != self.muscles.len()
        {
            return false;
        }
        let inputs = self.sense_with_muscle_contacts(shapes);
        self.actuate_from_inputs(network, &inputs)
    }

    /// Actuate from a network and then advance one tick. The boolean reports
    /// whether the network shape was accepted; integration still runs either
    /// way, so a game can keep a broken controller visible as passive physics.
    pub fn step_with_policy(
        &mut self,
        network: &Network,
        accel: Vec2,
        damping: Fixed,
        iterations: usize,
    ) -> bool {
        self.step_with_policy_and_colliders(network, accel, damping, iterations, &[])
    }

    /// Actuate from a network and advance one tick against static collision
    /// planes. Integration always runs; the boolean reports whether the
    /// network shape was accepted.
    pub fn step_with_policy_and_colliders(
        &mut self,
        network: &Network,
        accel: Vec2,
        damping: Fixed,
        iterations: usize,
        planes: &[CollisionPlane],
    ) -> bool {
        let accepted = self.actuate(network);
        self.step_with_colliders(accel, damping, iterations, planes);
        accepted
    }

    /// Actuate from a contact-aware network and advance one tick against the
    /// same collision planes. Integration always runs; the boolean reports
    /// whether the `(7 + muscle_count) → muscle_count` shape was accepted.
    pub fn step_with_contact_policy_and_colliders(
        &mut self,
        network: &Network,
        accel: Vec2,
        damping: Fixed,
        iterations: usize,
        planes: &[CollisionPlane],
    ) -> bool {
        let accepted = self.actuate_with_contacts(network, planes);
        self.step_with_colliders(accel, damping, iterations, planes);
        accepted
    }

    /// Actuate from a contact-aware network and advance one tick against mixed
    /// collision shapes. Integration always runs; the boolean reports whether
    /// the `(7 + muscle_count) → muscle_count` shape was accepted.
    pub fn step_with_contact_policy_and_shapes(
        &mut self,
        network: &Network,
        accel: Vec2,
        damping: Fixed,
        iterations: usize,
        shapes: &[CollisionShape],
    ) -> bool {
        let accepted = self.actuate_with_shapes(network, shapes);
        self.step_with_shapes(accel, damping, iterations, shapes);
        accepted
    }

    /// Actuate from a distributed-tactile network and advance one tick against
    /// mixed collision shapes. Integration always runs; the boolean reports
    /// whether the `(7 + 4 × muscle_count) → muscle_count` shape was accepted.
    pub fn step_with_muscle_contact_policy_and_shapes(
        &mut self,
        network: &Network,
        accel: Vec2,
        damping: Fixed,
        iterations: usize,
        shapes: &[CollisionShape],
    ) -> bool {
        let accepted = self.actuate_with_muscle_contacts(network, shapes);
        self.step_with_shapes(accel, damping, iterations, shapes);
        accepted
    }

    /// Actuate from a legacy `(4 + muscle_count)` network and advance one
    /// tick against mixed collision shapes. Integration always runs.
    pub fn step_with_policy_and_shapes(
        &mut self,
        network: &Network,
        accel: Vec2,
        damping: Fixed,
        iterations: usize,
        shapes: &[CollisionShape],
    ) -> bool {
        let accepted = self.actuate(network);
        self.step_with_shapes(accel, damping, iterations, shapes);
        accepted
    }

    /// Advance one fixed tick: Verlet integration followed by up to
    /// `iterations` muscle-relaxation sweeps in insertion order. A sweep
    /// without corrections ends relaxation for this tick.
    ///
    /// `accel` is acceleration for one tick (the same convention as
    /// [`crate::verlet`]); `damping` scales implicit velocity, with
    /// `Fixed::ONE` undamped and lower values dissipating energy.
    pub fn step(&mut self, accel: Vec2, damping: Fixed, iterations: usize) {
        self.step_with_colliders(accel, damping, iterations, &[]);
    }

    /// Advance one fixed tick against static collision planes. Planes are
    /// applied once after integration and again after every muscle-relaxation
    /// sweep, so constraints cannot leave particles inside the solid half-space
    /// when `iterations` is nonzero.
    pub fn step_with_colliders(
        &mut self,
        accel: Vec2,
        damping: Fixed,
        iterations: usize,
        planes: &[CollisionPlane],
    ) {
        self.integrate(accel, damping);
        self.solve_constraints(iterations, |body| body.resolve_shapes(planes));
    }

    /// Advance one fixed tick against mixed static collision shapes. Shapes
    /// are applied once after integration and again after every muscle sweep,
    /// in input slice order.
    pub fn step_with_shapes(
        &mut self,
        accel: Vec2,
        damping: Fixed,
        iterations: usize,
        shapes: &[CollisionShape],
    ) {
        self.integrate(accel, damping);
        self.solve_constraints(iterations, |body| body.resolve_shapes(shapes));
    }

    fn solve_constraints(&mut self, iterations: usize, mut resolve: impl FnMut(&mut Self) -> bool) {
        resolve(self);
        for _ in 0..iterations {
            let relaxed = self.relax_muscles();
            let collided = resolve(self);
            // Only a complete sweep without corrections is a fixed point.
            if !relaxed && !collided {
                break;
            }
        }
    }

    fn integrate(&mut self, accel: Vec2, damping: Fixed) {
        for i in 0..self.pos.len() {
            if self.pinned[i] {
                self.prev[i] = self.pos[i];
                continue;
            }
            let velocity = (self.pos[i] - self.prev[i]).scale(damping);
            let next = self.pos[i] + velocity + accel;
            self.prev[i] = self.pos[i];
            self.pos[i] = next;
        }
    }

    /// Passive strain `(len − rest) / rest` for one muscle, or zero when the
    /// muscle is invalid or has zero rest length.
    pub fn strain(&self, muscle: &Muscle) -> Fixed {
        if muscle.a >= self.pos.len() || muscle.b >= self.pos.len() || muscle.rest == Fixed::ZERO {
            return Fixed::ZERO;
        }
        let len = (self.pos[muscle.b] - self.pos[muscle.a]).len();
        (len - muscle.rest).div(muscle.rest)
    }

    fn sensor_prefix(&self, width: usize) -> Vec<Fixed> {
        let center = self.center();
        let velocity = self.mean_velocity();
        let mut out = Vec::with_capacity(width);
        out.extend_from_slice(&[center.x, center.y, velocity.x, velocity.y]);
        out
    }

    fn contact_sensor_vec(&self, contact_fraction: Fixed, contact_normal: Vec2) -> Vec<Fixed> {
        let mut out = self.sensor_prefix(7 + self.muscles.len());
        out.extend_from_slice(&[contact_fraction, contact_normal.x, contact_normal.y]);
        for muscle in &self.muscles {
            out.push(self.strain(muscle));
        }
        out
    }

    fn actuate_from_inputs(&mut self, network: &Network, inputs: &[Fixed]) -> bool {
        let Some(outputs) = network.eval(inputs) else {
            return false;
        };
        if outputs.len() != self.muscles.len() {
            return false;
        }
        for (muscle, &output) in self.muscles.iter_mut().zip(outputs.iter()) {
            muscle.actuation = output.clamp(Fixed::from_int(-1), Fixed::ONE);
        }
        true
    }

    fn contact_summary(&self, planes: &[CollisionPlane]) -> (Fixed, Vec2) {
        if self.pos.is_empty() {
            return (Fixed::ZERO, Vec2::ZERO);
        }
        let mut contacting_particles = 0_i128;
        let mut normal_x = 0_i128;
        let mut normal_y = 0_i128;
        let mut touches = 0_i128;
        for &pos in &self.pos {
            let mut particle_touching = false;
            for plane in planes {
                let signed = (pos - plane.point).dot(plane.normal);
                if signed <= CONTACT_TOLERANCE {
                    particle_touching = true;
                    normal_x += plane.normal.x.raw() as i128;
                    normal_y += plane.normal.y.raw() as i128;
                    touches += 1;
                }
            }
            if particle_touching {
                contacting_particles += 1;
            }
        }
        let count = self.pos.len() as i128;
        let fraction =
            Fixed::from_raw((contacting_particles * Fixed::ONE.raw() as i128 / count) as i32);
        let normal = if touches == 0 {
            Vec2::ZERO
        } else {
            Vec2::new(
                Fixed::from_raw((normal_x / touches) as i32),
                Fixed::from_raw((normal_y / touches) as i32),
            )
        };
        (fraction, normal)
    }

    fn resolve_shapes(&mut self, shapes: &[impl Copy + Into<CollisionShape>]) -> bool {
        if shapes.len() < ParticleBounds::MIN_SHAPES {
            return self.resolve_batch::<true>(shapes, 0..self.pos.len(), None);
        }
        // Trim pinned edges once per sweep. Only interior pins need checks
        // during projection, and pinning cannot change between shapes.
        let mut movable = (0..self.pos.len()).filter(|&i| !self.pinned[i]);
        let Some(first) = movable.next() else {
            return false;
        };
        let last = movable.next_back().unwrap_or(first);
        let particles = first..last + 1;
        let bounds = ParticleBounds::new(&self.pos[particles.clone()]);
        if self.pinned[particles.clone()].contains(&true) {
            self.resolve_mixed(shapes, particles, bounds)
        } else if (2..=OFFSET_CAPACITY).contains(&particles.len())
            && shapes.len() >= 2 * ParticleBounds::MIN_SHAPES
            && shapes[shapes.len() / 2 - 1].into().always_penetrates()
        {
            // Sample once halfway through a dense sweep, leaving at least
            // one batch to amortize packing. Already collapsed bodies can
            // share the entire sweep.
            let split = if bounds.as_ref().is_some_and(|b| b.lo == b.hi) {
                0
            } else {
                shapes.len() / 2
            };
            let (prefix, rest) = shapes.split_at(split);
            let mut corrected = self.resolve_batch::<false>(prefix, particles.clone(), bounds);
            corrected |= self.resolve_shared(rest, particles);
            corrected
        } else {
            self.resolve_batch::<false>(shapes, particles, bounds)
        }
    }

    #[inline(never)]
    fn resolve_shared(
        &mut self,
        shapes: &[impl Copy + Into<CollisionShape>],
        particles: core::ops::Range<usize>,
    ) -> bool {
        // Static shapes act independently on unpinned particles. Equal
        // Verlet states stay equal until the next muscle sweep.
        let first = particles.start;
        let mut sources = [0u8; OFFSET_CAPACITY];
        let mut recent = [0u8; 64];
        let mut end = first;
        for (offset, i) in particles.clone().enumerate() {
            let pos = self.pos[i];
            let prev = self.prev[i];
            // Separate distant clusters by position and coincident particles
            // by the low bits of their previous position. A slot collision
            // can only miss reuse: both positions must still match exactly.
            let cluster = (pos.x.raw() ^ pos.y.raw()) as u32 >> 28;
            let key = cluster ^ prev.x.raw() as u32 ^ prev.y.raw() as u32;
            let slot = key as usize % recent.len();
            let j = first + usize::from(recent[slot]);
            if i == first || pos != self.pos[j] || prev != self.prev[j] {
                recent[slot] = (end - first) as u8;
                self.pos[end] = pos;
                self.prev[end] = prev;
                end += 1;
            }
            sources[offset] = recent[slot];
        }
        let bounds = ParticleBounds::new(&self.pos[first..end]);
        let changed = self.resolve_batch::<false>(shapes, first..end, bounds);
        if end != particles.end {
            // Every source is at or before its destination. Expand backwards
            // even when no shape hit, before any muscle can read the arrays.
            for (i, &offset) in particles.zip(&sources).rev() {
                let j = first + usize::from(offset);
                self.pos[i] = self.pos[j];
                self.prev[i] = self.prev[j];
            }
        }
        changed
    }

    // Keep the offset buffer off the stack of the common unpinned path.
    #[inline(never)]
    fn resolve_mixed(
        &mut self,
        shapes: &[impl Copy + Into<CollisionShape>],
        particles: core::ops::Range<usize>,
        bounds: Option<ParticleBounds>,
    ) -> bool {
        // For mixed spans, pack movable offsets in particle order once per
        // sweep. Keep the direct scan for spans too large for byte offsets.
        if particles.len() > OFFSET_CAPACITY {
            return self.resolve_batch::<true>(shapes, particles, bounds);
        }
        let mut offsets = [0u8; OFFSET_CAPACITY];
        let first = particles.start;
        let mut count = 0;
        for (offset, &pin) in self.pinned[particles].iter().enumerate() {
            // A pinned entry leaves the slot for the next movable particle.
            offsets[count] = offset as u8;
            count += usize::from(!pin);
        }
        let indices = offsets[..count]
            .iter()
            .map(|&offset| first + usize::from(offset));
        // No later shape can reject a particle in this suffix. For scattered
        // movable particles, skip the last-hit cache as well as bounds updates.
        let split = shapes
            .iter()
            .rposition(|&s| {
                let shape = s.into();
                !matches!(shape, CollisionShape::Capsule(_)) || !shape.always_penetrates()
            })
            .map_or(0, |i| i + 1);
        let (prefix, rails) = shapes.split_at(split);
        let mut corrected = self.resolve_batch::<false>(prefix, indices.clone(), bounds);
        if rails.is_empty() {
            return corrected;
        }
        // Both ends of the trimmed span are movable. Keep sharing hits
        // when the first pair suggests the body has collapsed.
        if self.pos[first] == self.pos[first + usize::from(offsets[1])] {
            corrected |= self.resolve_batch::<false>(rails, indices, None);
            return corrected;
        }
        for &shape in rails {
            if let CollisionShape::Capsule(rail) = shape.into() {
                let project = capsule_projection::<false>(rail, ContactKind::Penetration);
                corrected |= self.resolve_penetrations::<false, false>(
                    indices.clone(),
                    &mut None,
                    rail.friction,
                    |pos| Some(radial_penetration(pos - project(pos)?, rail.radius)),
                );
            }
        }
        corrected
    }

    fn resolve_batch<const CHECK_PINS: bool>(
        &mut self,
        shapes: &[impl Copy + Into<CollisionShape>],
        particles: impl Iterator<Item = usize> + Clone,
        mut bounds: Option<ParticleBounds>,
    ) -> bool {
        // No later rejection can use the expanded bounds once every
        // remaining shape is guaranteed to penetrate.
        let bounded_len = if bounds.is_some() {
            shapes
                .iter()
                .rposition(|&s| !s.into().always_penetrates())
                .map_or(0, |i| i + 1)
        } else {
            0
        };
        let mut corrected = false;
        for (i, &shape) in shapes.iter().enumerate() {
            let shape = shape.into();
            if i == bounded_len {
                bounds = None;
            }
            if bounds
                .as_ref()
                .is_some_and(|b| b.excludes(&shape, ContactKind::Penetration))
            {
                continue;
            }
            corrected |= match shape {
                CollisionShape::Plane(plane) => self.resolve_penetrations::<CHECK_PINS, false>(
                    particles.clone(),
                    &mut bounds,
                    plane.friction,
                    |pos| {
                        let signed = (pos - plane.point).dot(plane.normal);
                        (signed < Fixed::ZERO).then_some((signed, plane.normal))
                    },
                ),
                // Even the maximum squared distance penetrates these shapes.
                // Skip per-particle rejection, not the projection itself.
                CollisionShape::Circle(circle) if shape.always_penetrates() => self
                    .resolve_penetrations::<CHECK_PINS, true>(
                        particles.clone(),
                        &mut bounds,
                        circle.friction,
                        |pos| Some(radial_penetration(pos - circle.center, circle.radius)),
                    ),
                CollisionShape::Capsule(capsule) if shape.always_penetrates() => {
                    let project = capsule_projection::<false>(capsule, ContactKind::Penetration);
                    self.resolve_penetrations::<CHECK_PINS, true>(
                        particles.clone(),
                        &mut bounds,
                        capsule.friction,
                        |pos| Some(radial_penetration(pos - project(pos)?, capsule.radius)),
                    )
                }
                CollisionShape::Circle(circle) => self.resolve_penetrations::<CHECK_PINS, false>(
                    particles.clone(),
                    &mut bounds,
                    circle.friction,
                    circle_query(circle, ContactKind::Penetration),
                ),
                CollisionShape::Capsule(capsule) => self.resolve_penetrations::<CHECK_PINS, false>(
                    particles.clone(),
                    &mut bounds,
                    capsule.friction,
                    capsule_query(capsule, ContactKind::Penetration),
                ),
            };
        }
        corrected
    }

    fn resolve_penetrations<const CHECK_PINS: bool, const REUSE_HITS: bool>(
        &mut self,
        particles: impl Iterator<Item = usize>,
        bounds: &mut Option<ParticleBounds>,
        friction: Fixed,
        contact: impl Fn(Vec2) -> Option<(Fixed, Vec2)>,
    ) -> bool {
        // Cache values rather than the index of a particle to read back.
        let mut last_hit: Option<RadialHit> = None;
        let mut corrected = false;
        for i in particles {
            if CHECK_PINS && self.pinned[i] {
                continue;
            }
            // Equal positions share the normal and projection (already in
            // bounds), but not necessarily the incoming velocity.
            if let Some(hit) = &mut last_hit {
                if self.pos[i] == hit.pos {
                    let prev = self.prev[i];
                    if prev != hit.prev {
                        hit.prev = prev;
                        hit.projected_prev =
                            Self::contact_prev(hit.projected, hit.pos - prev, hit.normal, friction);
                    }
                    self.pos[i] = hit.projected;
                    self.prev[i] = hit.projected_prev;
                    continue;
                }
            }
            if let Some((signed, normal)) = contact(self.pos[i]) {
                let pos = self.pos[i];
                let prev = self.prev[i];
                self.resolve_contact(i, signed, normal, friction);
                if REUSE_HITS {
                    last_hit = Some(RadialHit {
                        pos,
                        prev,
                        normal,
                        projected: self.pos[i],
                        projected_prev: self.prev[i],
                    });
                }
                // This projection can move a particle into a later shape.
                if let Some(bounds) = bounds {
                    bounds.include(self.pos[i]);
                }
                corrected = true;
            }
        }
        corrected
    }

    #[inline(always)]
    fn resolve_contact(&mut self, index: usize, signed: Fixed, normal: Vec2, friction: Fixed) {
        let velocity_before = self.pos[index] - self.prev[index];
        self.pos[index] = self.pos[index] - normal.scale(signed);
        self.prev[index] = Self::contact_prev(self.pos[index], velocity_before, normal, friction);
    }

    #[inline(always)]
    fn contact_prev(projected: Vec2, velocity_before: Vec2, normal: Vec2, friction: Fixed) -> Vec2 {
        if velocity_before == Vec2::ZERO {
            return projected;
        }
        let mut velocity = velocity_before;
        let normal_speed = velocity_before.dot(normal);
        if normal_speed < Fixed::ZERO {
            velocity = velocity - normal.scale(normal_speed);
        }
        // With zero friction the split and recombination cancel unless
        // the subtraction saturates.
        // For |v| <= 2048 and |n| <= 2 per axis, |v · n| <= 8192, so each
        // tangential component is bounded by 2048 + 2 * 8192.
        let max_abs = |v: Vec2| v.x.raw().unsigned_abs().max(v.y.raw().unsigned_abs());
        if friction != Fixed::ZERO
            || max_abs(normal) > Fixed::from_int(2).raw() as u32
            || max_abs(velocity) > Fixed::from_int(2048).raw() as u32
        {
            // Only inward motion changed. Its rounded projection can
            // still have a nonzero normal component.
            let speed = if normal_speed < Fixed::ZERO {
                velocity.dot(normal)
            } else {
                normal_speed
            };
            let normal_velocity = normal.scale(speed);
            velocity = Self::apply_friction(velocity, normal_velocity, friction);
        }
        projected - velocity
    }

    fn apply_friction(velocity: Vec2, normal_velocity: Vec2, friction: Fixed) -> Vec2 {
        // All colliders clamp friction to [0, 1]. Keep the saturated
        // subtraction, but scaling its result down and adding it back
        // cannot overshoot either endpoint, even with rounding toward -∞.
        let keep = i64::from(Fixed::ONE.raw() - friction.raw());
        let combine = |v: Fixed, n: Fixed| {
            let tangent = i64::from((v - n).raw());
            let retained = (tangent * keep).div_euclid(i64::from(Fixed::ONE.raw()));
            Fixed::from_raw(n.raw() + retained as i32)
        };
        Vec2::new(
            combine(velocity.x, normal_velocity.x),
            combine(velocity.y, normal_velocity.y),
        )
    }

    fn relax_muscles(&mut self) -> bool {
        let mut corrected = false;
        for muscle in &self.muscles {
            let (ia, ib) = muscle.endpoints();
            if ia >= self.pos.len() || ib >= self.pos.len() || muscle.stiffness == Fixed::ZERO {
                continue;
            }
            let (pinned_a, pinned_b) = (self.pinned[ia], self.pinned[ib]);
            if pinned_a && pinned_b {
                continue;
            }
            let delta = self.pos[ib] - self.pos[ia];
            let len = delta.len();
            if len == Fixed::ZERO {
                continue;
            }
            let err = len - muscle.actuated_rest();
            let ratio = err.div(len);
            if ratio == Fixed::ZERO {
                continue;
            }
            let mut correction = delta.scale(ratio);
            if muscle.stiffness != Fixed::ONE {
                correction = correction.scale(muscle.stiffness);
            }
            let correction = correction.scale(Fixed::from_ratio(1, 2));
            // A nonzero length error can still round to zero displacement.
            if correction == Vec2::ZERO {
                continue;
            }
            corrected = true;
            if pinned_a {
                self.pos[ib] = self.pos[ib] - correction.scale(Fixed::from_int(2));
            } else if pinned_b {
                self.pos[ia] = self.pos[ia] + correction.scale(Fixed::from_int(2));
            } else {
                self.pos[ia] = self.pos[ia] + correction;
                self.pos[ib] = self.pos[ib] - correction;
            }
        }
        corrected
    }
}

impl DetHash for SoftBody {
    fn det_hash(&self, h: &mut Fnv1a) {
        h.write_u64(self.pos.len() as u64);
        for i in 0..self.pos.len() {
            self.pos[i].det_hash(h);
            self.prev[i].det_hash(h);
            h.write_u8(u8::from(self.pinned[i]));
        }
        h.write_u64(self.muscles.len() as u64);
        for muscle in &self.muscles {
            muscle.det_hash(h);
        }
    }
}

struct ParticleBounds {
    lo: Vec2,
    hi: Vec2,
}

impl ParticleBounds {
    const MIN_SHAPES: usize = 4;

    fn for_shapes(points: &[Vec2], shape_count: usize) -> Option<Self> {
        // Avoid an extra particle scan for small environments.
        if shape_count < Self::MIN_SHAPES {
            return None;
        }
        Self::new(points)
    }

    fn new(points: &[Vec2]) -> Option<Self> {
        let (&first, rest) = points.split_first()?;
        let mut bounds = Self {
            lo: first,
            hi: first,
        };
        for &pos in rest {
            bounds.include(pos);
        }
        Some(bounds)
    }

    fn include(&mut self, pos: Vec2) {
        self.lo = Vec2::min(self.lo, pos);
        self.hi = Vec2::max(self.hi, pos);
    }

    fn contains(&self, pos: Vec2) -> bool {
        // Translate the inclusive interval to [0, hi - lo]. Values below
        // lo wrap past its width, even if the interval straddles zero.
        let within = |v: Fixed, lo: Fixed, hi: Fixed| {
            v.raw().wrapping_sub(lo.raw()) as u32 <= hi.raw().abs_diff(lo.raw())
        };
        within(pos.x, self.lo.x, self.hi.x) & within(pos.y, self.lo.y, self.hi.y)
    }

    fn excludes(&self, shape: &CollisionShape, kind: ContactKind) -> bool {
        match shape {
            CollisionShape::Plane(plane) => {
                // The corner minimizing signed distance is the deepest point.
                let extreme = |normal, lo, hi| if normal < Fixed::ZERO { hi } else { lo };
                let corner = Vec2::new(
                    extreme(plane.normal.x, self.lo.x, self.hi.x),
                    extreme(plane.normal.y, self.lo.y, self.hi.y),
                );
                let signed = (corner - plane.point).dot(plane.normal);
                match kind {
                    ContactKind::Penetration => signed >= Fixed::ZERO,
                    ContactKind::Tactile => signed > CONTACT_TOLERANCE,
                }
            }
            CollisionShape::Circle(circle) => {
                let nearest = circle.center.clamp(self.lo, self.hi);
                kind.outside(nearest.distance_sq(circle.center), circle.radius)
            }
            CollisionShape::Capsule(capsule) => {
                // The segment box contains every rounded closest point.
                let lo = Vec2::min(capsule.a, capsule.b);
                let hi = Vec2::max(capsule.a, capsule.b);
                // Overlap gives a nonpositive difference; otherwise the two
                // inner endpoints delimit the gap on that axis.
                let gap = Vec2::max(Vec2::ZERO, Vec2::max(lo, self.lo) - Vec2::min(hi, self.hi));
                kind.outside(gap.len_sq(), capsule.radius)
            }
        }
    }
}

#[derive(Clone, Copy)]
enum ContactKind {
    Tactile,
    Penetration,
}

impl ContactKind {
    fn first_excluded(self, radius: Fixed) -> i64 {
        // Fixed::sqrt floors the scaled root. The first excluded raw length
        // is the radius itself for penetration, but beyond tolerance for touch.
        let radius = radius.raw() as i64;
        match self {
            Self::Tactile => radius + CONTACT_TOLERANCE.raw() as i64 + 1,
            Self::Penetration => radius,
        }
    }

    fn outside(self, squared: Fixed, radius: Fixed) -> bool {
        let outside = self.first_excluded(radius);
        squared.raw() as i64 * Fixed::ONE.raw() as i64 >= outside * outside
    }

    fn bounds(self, a: Vec2, b: Vec2, radius: Fixed) -> ParticleBounds {
        // Every rounded projection is inside the segment box. A circle uses a == b.
        // Even a saturated squared distance can count as a contact.
        if !self.outside(Fixed::MAX, radius) {
            return ParticleBounds {
                lo: Vec2::new(Fixed::MIN, Fixed::MIN),
                hi: Vec2::new(Fixed::MAX, Fixed::MAX),
            };
        }
        // At cutoff + 256 raw units, one squared component alone exceeds
        // cutoff² by at least one Q16.16 quantum before truncation.
        let pad = Fixed::from_raw((self.first_excluded(radius) + 255) as i32);
        let margin = Vec2::new(pad, pad);
        ParticleBounds {
            lo: Vec2::min(a, b) - margin,
            hi: Vec2::max(a, b) + margin,
        }
    }
}

struct RadialHit {
    pos: Vec2,
    prev: Vec2,
    normal: Vec2,
    projected: Vec2,
    projected_prev: Vec2,
}

fn radial_contact(delta: Vec2, radius: Fixed, kind: ContactKind) -> Option<(Fixed, Vec2)> {
    let squared = delta.len_sq();
    if kind.outside(squared, radius) {
        return None;
    }
    Some(radial_geometry(delta, radius, squared))
}

fn radial_penetration(delta: Vec2, radius: Fixed) -> (Fixed, Vec2) {
    radial_geometry(delta, radius, delta.len_sq())
}

fn radial_normal(delta: Vec2, length: Fixed) -> Vec2 {
    Vec2::new(delta.x.div(length), delta.y.div(length))
}

fn radial_geometry(delta: Vec2, radius: Fixed, squared: Fixed) -> (Fixed, Vec2) {
    // Keep the saturated case separate so both divisions can use a
    // constant divisor without approximating the normal with a reciprocal.
    let contact = |length: Fixed| (length - radius, radial_normal(delta, length));
    match squared {
        Fixed::ZERO => (-radius, Vec2::new(Fixed::ONE, Fixed::ZERO)),
        Fixed::MAX => contact(Fixed::MAX.sqrt()),
        _ => contact(squared.sqrt()),
    }
}

fn circle_query(
    circle: CollisionCircle,
    kind: ContactKind,
) -> impl Fn(Vec2) -> Option<(Fixed, Vec2)> {
    let reach = kind.bounds(circle.center, circle.center, circle.radius);
    move |pos| {
        if !reach.contains(pos) {
            return None;
        }
        radial_contact(pos - circle.center, circle.radius, kind)
    }
}

fn capsule_query(
    capsule: CollisionCapsule,
    kind: ContactKind,
) -> impl Fn(Vec2) -> Option<(Fixed, Vec2)> {
    let reach = kind.bounds(capsule.a, capsule.b, capsule.radius);
    let project = capsule_projection::<true>(capsule, kind);
    move |pos| {
        if !reach.contains(pos) {
            return None;
        }
        radial_contact(pos - project(pos)?, capsule.radius, kind)
    }
}

fn capsule_projection<const CHECK_STRIP: bool>(
    capsule: CollisionCapsule,
    kind: ContactKind,
) -> impl Fn(Vec2) -> Option<Vec2> {
    let lo = Vec2::min(capsule.a, capsule.b);
    let hi = Vec2::max(capsule.a, capsule.b);
    let strip = (lo.x != hi.x && lo.y != hi.y).then(|| RailStrip::new(capsule, kind));
    let projection = strip
        .as_ref()
        .map_or(RailProjection::Reduced(0), RailStrip::projection);
    move |pos| {
        // For an axis-aligned segment (including a single point) the box is
        // the segment itself. Only diagonal rails need a projection.
        let nearest = if let Some(strip) = &strip {
            if CHECK_STRIP && strip.excludes(pos) {
                return None;
            }
            strip.closest(capsule, pos, projection)
        } else {
            pos.clamp(lo, hi)
        };
        Some(nearest)
    }
}

fn raw_offset(to: Vec2, from: Vec2) -> (i128, i128) {
    (
        i128::from(to.x.raw()) - i128::from(from.x.raw()),
        i128::from(to.y.raw()) - i128::from(from.y.raw()),
    )
}

#[derive(Clone, Copy)]
enum RailProjection {
    Reduced(u32),
    Wide(u64),
}

struct RailStrip {
    sx: i64,
    sy: i64,
    offset: i64,
    limit: u64,
}

impl RailStrip {
    fn new(capsule: CollisionCapsule, kind: ContactKind) -> Self {
        let (sx, sy) = raw_offset(capsule.b, capsule.a);
        // An in-range rounded projection differs by at most cutoff + 255 per
        // axis. The exact point on the line is less than one raw unit farther.
        let limit = if kind.outside(Fixed::MAX, capsule.radius) {
            let reach = i128::from(kind.first_excluded(capsule.radius)) + 256;
            // With saturation ruled out, reach < 2^24 and the sum < 2^33.
            ((sx.abs() + sy.abs()) * reach) as u64
        } else {
            u64::MAX
        };
        // Expand s × (pos - a) so only the position varies per particle.
        let offset = sy * i128::from(capsule.a.x.raw()) - sx * i128::from(capsule.a.y.raw());
        Self {
            sx: sx as i64,
            sy: sy as i64,
            offset: offset as i64,
            limit,
        }
    }

    fn excludes(&self, pos: Vec2) -> bool {
        // Each product fits i64 (a 32-bit magnitude times a signed i32),
        // but the full cross product can exceed its range. The magnitude
        // of its signed residue is a lower bound, so wrapping can only
        // admit an extra candidate for the exact projection.
        let x = self.sy * i64::from(pos.x.raw());
        let y = self.sx * i64::from(pos.y.raw());
        y.wrapping_sub(x).wrapping_add(self.offset).unsigned_abs() > self.limit
    }

    fn projection_shift(&self) -> Option<u32> {
        // RailStrip is only used for diagonals, so the direction is nonzero.
        // Its common power of two cancels in d * (p · d) / (d · d).
        let components = (self.sx.unsigned_abs() | self.sy.unsigned_abs()) as u32;
        let shift = components.trailing_zeros();
        let bits = 32 - components.leading_zeros() - shift;
        // With b <= 20 bits per reduced component, even a 32-bit raw
        // difference gives |p · d| < 2^53. Only interior points reach
        // multiplication: p · d < (d · d) << shift, so each numerator
        // has magnitude below 2^(3b + 1 + shift).
        (3 * bits + shift <= 62).then_some(shift)
    }

    fn projection(&self) -> RailProjection {
        if let Some(shift) = self.projection_shift() {
            return RailProjection::Reduced(shift);
        }
        // Each position difference is < 2^32 in magnitude. Bound the dot
        // product below 2^63 and the squared length at most 2^62.
        if self.sx.abs() + self.sy.abs() > 1 << 31 {
            return RailProjection::Wide(0);
        }
        let denom = (self.sx * self.sx + self.sy * self.sy) as u64;
        let divisor = (denom << denom.leading_zeros()) >> 32;
        RailProjection::Wide(u64::MAX / divisor)
    }

    fn closest(&self, capsule: CollisionCapsule, pos: Vec2, projection: RailProjection) -> Vec2 {
        let shift = match projection {
            RailProjection::Reduced(shift) => shift,
            RailProjection::Wide(factor) => return self.closest_wide(capsule, pos, factor),
        };
        let dx = self.sx >> shift;
        let dy = self.sy >> shift;
        let ax = i64::from(capsule.a.x.raw());
        let ay = i64::from(capsule.a.y.raw());
        let dot = (i64::from(pos.x.raw()) - ax) * dx + (i64::from(pos.y.raw()) - ay) * dy;
        if dot <= 0 {
            return capsule.a;
        }
        if dot >= self.sx * dx + self.sy * dy {
            return capsule.b;
        }
        let denom = dx * dx + dy * dy;
        Vec2::new(
            Fixed::from_raw((ax + dx * dot / denom) as i32),
            Fixed::from_raw((ay + dy * dot / denom) as i32),
        )
    }

    #[inline(never)]
    fn closest_wide(&self, capsule: CollisionCapsule, pos: Vec2, factor: u64) -> Vec2 {
        // A normalized divisor fits in 32 bits, so a real factor is never zero.
        if factor == 0 {
            return closest_on_segment(capsule, pos);
        }
        let (dx, dy) = (self.sx, self.sy);
        let ax = i64::from(capsule.a.x.raw());
        let ay = i64::from(capsule.a.y.raw());
        let dot = (i64::from(pos.x.raw()) - ax) * dx + (i64::from(pos.y.raw()) - ay) * dy;
        if dot <= 0 {
            return capsule.a;
        }
        let denom = dx * dx + dy * dy;
        if dot >= denom {
            return capsule.b;
        }
        // In Q32 units, truncating the normalized divisor adds < 2.
        // The reciprocal is short by at most 2^-64, losing < 1 unit for
        // a normalized dot < 2^64. Taking the high half loses < 1 more.
        // Either way |d| < 2^31 leaves at most one step to correct.
        let shift = denom.leading_zeros();
        let ratio = ((u128::from((dot as u64) << shift) * u128::from(factor)) >> 64) as u64;
        let offset = |d: i64| {
            // ratio <= 2^32 + 1 and |d| < 2^31 on a diagonal.
            let q = (ratio as i64 * d) >> 32;
            // For a negative numerator n, truncate toward zero via
            // ceil(n / D) = floor((n - 1) / D) + 1, even at exact multiples.
            let negative = i64::from(d < 0);
            // The exact residual lies in [-denom, 2 * denom), so its low
            // 64 bits suffice even when the individual products overflow.
            let residual = dot.wrapping_mul(d).wrapping_sub(q.wrapping_mul(denom)) - negative;
            q + negative + i64::from(residual >= denom) - i64::from(residual < 0)
        };
        Vec2::new(
            Fixed::from_raw((ax + offset(dx)) as i32),
            Fixed::from_raw((ay + offset(dy)) as i32),
        )
    }
}

fn closest_on_segment(capsule: CollisionCapsule, pos: Vec2) -> Vec2 {
    // Evaluate the closest-point ratio in raw integer units so short segments
    // do not disappear through Q16.16 `len_sq` rounding.
    let ax = capsule.a.x.raw() as i128;
    let ay = capsule.a.y.raw() as i128;
    let (sx, sy) = raw_offset(capsule.b, capsule.a);
    let (px, py) = raw_offset(pos, capsule.a);
    let len_sq = sx * sx + sy * sy;
    let projection = px * sx + py * sy;
    if projection <= 0 {
        capsule.a
    } else if projection >= len_sq {
        capsule.b
    } else {
        Vec2::new(
            Fixed::from_raw((ax + sx * projection / len_sq) as i32),
            Fixed::from_raw((ay + sy * projection / len_sq) as i32),
        )
    }
}

// Keep shape dispatch in the particle loop for small and plane-only scans.
#[inline(always)]
fn tactile_contact(shape: CollisionShape, pos: Vec2) -> Option<(Fixed, Vec2)> {
    match shape {
        CollisionShape::Plane(plane) => {
            let signed = (pos - plane.point).dot(plane.normal);
            (signed <= CONTACT_TOLERANCE).then_some((signed, plane.normal))
        }
        CollisionShape::Circle(circle) => {
            radial_contact(pos - circle.center, circle.radius, ContactKind::Tactile)
        }
        CollisionShape::Capsule(capsule) => capsule_query(capsule, ContactKind::Tactile)(pos),
    }
}

fn grid_coord(index: usize, spacing: Fixed) -> Fixed {
    let capped = index.min(32767) as i32;
    spacing.mul(Fixed::from_int(capped))
}

fn mean_vec(values: impl ExactSizeIterator<Item = Vec2>) -> Vec2 {
    let count = values.len();
    if count == 0 {
        return Vec2::ZERO;
    }
    let mut x = 0_i128;
    let mut y = 0_i128;
    for v in values {
        x += v.x.raw() as i128;
        y += v.y.raw() as i128;
    }
    let count = count as i128;
    Vec2::new(
        Fixed::from_raw((x / count) as i32),
        Fixed::from_raw((y / count) as i32),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::neural::{Activation, Layer};
    use crate::world_hash::hash_state;

    fn f(num: i32, den: i32) -> Fixed {
        Fixed::from_ratio(num, den)
    }

    fn v(x: i32, y: i32) -> Vec2 {
        Vec2::new(Fixed::from_int(x), Fixed::from_int(y))
    }

    fn rv(x: i32, y: i32) -> Vec2 {
        Vec2::new(Fixed::from_raw(x), Fixed::from_raw(y))
    }

    fn constant_network(inputs: usize, outputs: usize, bias: Fixed) -> Network {
        let layer = Layer::new(
            inputs,
            outputs,
            &vec![Fixed::ZERO; inputs * outputs],
            &vec![bias; outputs],
            Activation::Tanh,
        )
        .expect("shape is valid");
        Network::new(inputs, vec![layer]).expect("chain is valid")
    }

    #[test]
    fn muscle_actuation_contracts_and_relaxes() {
        let mut muscle = Muscle::new(0, 1, Fixed::from_int(4)).with_response(Fixed::ONE, f(1, 4));
        assert_eq!(muscle.endpoints(), (0, 1));
        assert_eq!(muscle.actuated_rest(), Fixed::from_int(4));
        muscle.actuation = Fixed::ONE;
        assert_eq!(muscle.clamped_actuation(), Fixed::ONE);
        assert_eq!(muscle.actuated_rest(), Fixed::from_int(3));
        muscle.actuation = Fixed::from_int(-1);
        assert_eq!(muscle.actuated_rest(), Fixed::from_int(5));
        muscle.actuation = Fixed::from_int(8);
        assert_eq!(muscle.actuated_rest(), Fixed::from_int(3));
    }

    #[test]
    fn invalid_muscles_and_empty_body_are_safe() {
        let mut body = SoftBody::new(&[]);
        assert!(body.is_empty());
        assert_eq!(body.center(), Vec2::ZERO);
        assert_eq!(body.mean_velocity(), Vec2::ZERO);
        assert_eq!(body.velocity(0), None);
        assert!(!body.add_muscle(0, 0, Fixed::ONE));
        assert!(!body.add_muscle_config(Muscle::new(0, 1, Fixed::ONE)));
        body.pin(0);
        body.unpin(0);
        assert!(!body.is_pinned(0));
        body.set_position(0, Vec2::ZERO);
        body.step(Vec2::ZERO, Fixed::ONE, 4);
        assert_eq!(body.sense().len(), 4);
    }

    #[test]
    fn idle_constraints_stop_after_one_sweep() {
        let mut body = SoftBody::new(&[v(0, 0), v(2, 0), v(4, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::ONE));
        assert!(body.add_muscle(1, 2, Fixed::ONE));
        body.pin(0);
        body.pin(1);
        body.muscles_mut()[1].stiffness = Fixed::ZERO;
        let before = body.clone();
        let mut passes = 0;
        body.solve_constraints(8, |_| {
            passes += 1;
            false
        });
        assert_eq!(passes, 2); // Initial collision pass plus one full sweep.
        assert_eq!(body, before);

        body.muscles_mut()[1].stiffness = f(1, 2);
        body.step(Vec2::ZERO, Fixed::ONE, 4);
        assert!(body.positions()[2].x < f(7, 2));
    }

    #[test]
    fn relaxation_preserves_the_first_representable_ratio_in_both_directions() {
        let len = Fixed::from_int(2);
        for error in [-2, -1, 0, 1, 2] {
            let mut body = SoftBody::new(&[v(0, 0), v(2, 0)]);
            assert!(body.add_muscle(0, 1, len - Fixed::from_raw(error)));
            let expected = Fixed::from_raw(error / 2);
            assert_eq!(body.relax_muscles(), expected != Fixed::ZERO);
            assert_eq!(body.positions()[0].x, expected);
            assert_eq!(body.positions()[1].x, len - expected);
        }
    }

    #[test]
    fn convergence_uses_the_rounded_displacement_not_the_length_error() {
        let unit = Fixed::from_raw(1);
        let mut body = SoftBody::new(&[v(0, 0), v(1, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::ONE - unit));
        body.pin(0);

        // Half a positive quantum floors to zero before the pinned-end doubling.
        let before = body.clone();
        let mut passes = 0;
        body.solve_constraints(8, |_| {
            passes += 1;
            false
        });
        assert_eq!(passes, 2);
        assert_eq!(body, before);

        // Half a negative quantum floors to -1, so this correction must survive.
        body.muscles_mut()[0].rest = Fixed::ONE + unit;
        assert!(body.relax_muscles());
        assert_eq!(body.positions()[1].x, Fixed::ONE + Fixed::from_raw(2));
        assert!(!body.relax_muscles());
    }

    #[test]
    fn collision_corrections_keep_idle_muscles_from_ending_the_solve() {
        // The slope projects the particle back through the wall on every pass.
        let wall = CollisionPlane::new(Vec2::ZERO, v(1, 0), Fixed::ZERO).expect("wall");
        let slope = CollisionPlane::new(Vec2::ZERO, v(-1, 1), Fixed::ZERO).expect("slope");
        let planes = [wall, slope];
        let shapes = planes.map(CollisionShape::from);
        let initial = SoftBody::new(&[v(0, -8)]);
        let mut expected = initial.clone();
        for iterations in 0..=5 {
            let previous = expected.clone();
            expected.resolve_shapes(&planes);
            assert_ne!(expected, previous);
            let mut body = initial.clone();
            body.step_with_colliders(Vec2::ZERO, Fixed::ONE, iterations, &planes);
            assert_eq!(body, expected);
            let mut mixed = initial.clone();
            mixed.step_with_shapes(Vec2::ZERO, Fixed::ONE, iterations, &shapes);
            assert_eq!(mixed, expected);
        }
    }

    #[test]
    fn grid_has_structural_and_shear_muscles() {
        let body = SoftBody::grid(3, 2, Fixed::from_int(2));
        assert_eq!(body.particle_count(), 6);
        // structural: (3−1)*2 + (2−1)*3 = 7; shear: 2*(3−1)*(2−1) = 4.
        assert_eq!(body.muscle_count(), 11);
        assert_eq!(body.positions()[4], v(2, 2));
        assert!(
            body.muscles().iter().all(|m| body.strain(m) == Fixed::ZERO),
            "a generated grid should begin exactly at rest"
        );
    }

    #[test]
    fn damped_muscle_converges_to_actuated_rest() {
        let mut body = SoftBody::new(&[v(0, 0), v(6, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(4)));
        body.muscles_mut()[0].actuation = Fixed::ONE; // target 3 with default scale 1/4
        for _ in 0..128 {
            body.step(Vec2::ZERO, f(9, 10), 8);
        }
        let len = (body.positions()[1] - body.positions()[0]).len();
        assert!((len - Fixed::from_int(3)).abs() < f(1, 8), "len {len:?}");
    }

    #[test]
    fn positive_network_output_contracts_the_muscle() {
        let mut body = SoftBody::new(&[v(0, 0), v(4, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(4)));
        let net = constant_network(5, 1, Fixed::ONE);
        assert!(body.actuate(&net));
        let actuation = body.muscles()[0].actuation;
        assert!(actuation > Fixed::ZERO && actuation < Fixed::ONE);
        assert!(body.muscles()[0].actuated_rest() < Fixed::from_int(4));
        assert_eq!(body.sense().len(), 5);
    }

    #[test]
    fn wrong_network_shape_is_rejected_without_mutation() {
        let mut body = SoftBody::new(&[v(0, 0), v(4, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(4)));
        let bad_input = constant_network(4, 1, Fixed::ONE);
        let bad_output = constant_network(5, 2, Fixed::ONE);
        assert!(!body.actuate(&bad_input));
        assert!(!body.actuate(&bad_output));
        assert_eq!(body.muscles()[0].actuation, Fixed::ZERO);
    }

    #[test]
    fn step_with_policy_reports_shape_but_integrates_passively() {
        let mut body = SoftBody::new(&[v(0, 0)]);
        let net = constant_network(5, 0, Fixed::ZERO);
        assert!(!body.step_with_policy(&net, Vec2::new(Fixed::ZERO, Fixed::ONE), Fixed::ONE, 0));
        assert_eq!(body.positions()[0].y, Fixed::ONE);
    }

    #[test]
    fn free_fall_matches_verlet_closed_form() {
        let mut body = SoftBody::new(&[v(0, 0)]);
        let accel = Vec2::new(Fixed::ZERO, Fixed::ONE);
        for t in 1..6 {
            body.step(accel, Fixed::ONE, 0);
            assert_eq!(body.positions()[0].y, Fixed::from_int(t * (t + 1) / 2));
        }
    }

    #[test]
    fn pinned_particle_does_not_move() {
        let mut body = SoftBody::new(&[v(0, 0), v(2, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(2)));
        body.pin(0);
        assert!(body.is_pinned(0));
        let accel = Vec2::new(Fixed::ZERO, Fixed::ONE);
        for _ in 0..8 {
            body.step(accel, Fixed::ONE, 4);
        }
        assert_eq!(body.positions()[0], Vec2::ZERO);
        body.unpin(0);
        assert!(!body.is_pinned(0));
        body.set_position(1, v(2, 0));
        assert_eq!(body.velocity(1), Some(Vec2::ZERO));
    }

    #[test]
    fn center_uses_exact_wide_accumulation() {
        let body = SoftBody::new(&[
            Vec2::new(Fixed::MAX, Fixed::ZERO),
            Vec2::new(Fixed::MAX, Fixed::ZERO),
            Vec2::new(Fixed::MIN, Fixed::ZERO),
        ]);
        assert_eq!(body.center().x.raw(), 715_827_882);
    }

    #[test]
    fn mean_velocity_saturates_each_delta_before_wide_accumulation() {
        let high = Vec2::new(Fixed::MAX, Fixed::MIN);
        let low = Vec2::new(Fixed::MIN, Fixed::MAX);
        let mut body = SoftBody::new(&[high, high, low]);
        body.prev.copy_from_slice(&[low, low, high]);
        let velocity = body.mean_velocity();
        assert_eq!(velocity.x.raw(), 715_827_882);
        assert_eq!(velocity.y.raw(), -715_827_883);
        assert_eq!(
            &body.sense_with_shapes(&[])[2..4],
            &[velocity.x, velocity.y]
        );
    }

    #[test]
    fn sense_reports_centroid_velocity_and_strain() {
        let mut body = SoftBody::new(&[v(0, 0), v(4, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(2)));
        body.set_position(1, v(6, 0));
        // set_position clears velocity, so move it manually through one step.
        body.step(Vec2::new(Fixed::ONE, Fixed::ZERO), Fixed::ONE, 0);
        let sense = body.sense();
        assert_eq!(sense.len(), 5);
        assert_eq!(sense[0], Fixed::from_int(4));
        assert_eq!(sense[1], Fixed::ZERO);
        assert_eq!(sense[2], Fixed::ONE);
        assert_eq!(sense[3], Fixed::ZERO);
        assert!(sense[4] > Fixed::ONE, "stretched strain {:?}", sense[4]);
    }

    #[test]
    fn collision_plane_normalizes_and_clamps_friction() {
        let plane = CollisionPlane::new(v(0, 4), v(0, -2), Fixed::from_int(7)).expect("plane");
        assert_eq!(plane.point(), v(0, 4));
        assert_eq!(plane.normal(), Vec2::new(Fixed::ZERO, Fixed::from_int(-1)));
        assert_eq!(plane.friction(), Fixed::ONE);
        assert!(CollisionPlane::new(Vec2::ZERO, Vec2::ZERO, Fixed::ZERO).is_none());
        let frictionless = CollisionPlane::new(Vec2::ZERO, v(0, -1), Fixed::from_int(-2))
            .expect("negative friction clamps");
        assert_eq!(frictionless.friction(), Fixed::ZERO);
    }

    #[test]
    fn floor_collision_catches_falling_particle() {
        let floor = CollisionPlane::new(v(0, 4), v(0, -1), Fixed::ZERO).expect("floor");
        let mut body = SoftBody::new(&[v(0, 0)]);
        let gravity = Vec2::new(Fixed::ZERO, Fixed::ONE);
        for _ in 0..16 {
            body.step_with_colliders(gravity, Fixed::ONE, 0, &[floor]);
        }
        assert_eq!(body.positions()[0].y, Fixed::from_int(4));
        assert_eq!(body.velocity(0), Some(Vec2::ZERO));
    }

    #[test]
    fn contact_removes_inward_velocity_and_applies_friction() {
        let floor = CollisionPlane::new(v(0, 4), v(0, -1), f(1, 2)).expect("floor");
        let mut body = SoftBody::new(&[v(0, 4)]);
        body.set_position(0, Vec2::new(Fixed::ZERO, Fixed::from_int(5)));
        // Hand-authored pre-collision implicit velocity: right 4, down 2.
        let pos = body.positions()[0];
        body.prev[0] = pos - Vec2::new(Fixed::from_int(4), Fixed::from_int(2));
        body.step_with_colliders(Vec2::ZERO, Fixed::ONE, 0, &[floor]);
        assert_eq!(body.positions()[0].y, Fixed::from_int(4));
        let velocity = body.velocity(0).expect("particle exists");
        assert_eq!(velocity.x, Fixed::from_int(2));
        assert_eq!(velocity.y, Fixed::ZERO);
    }

    #[test]
    fn friction_preserves_saturated_differences_and_negative_rounding() {
        let extremes = rv(i32::MIN, i32::MAX);
        for (velocity, normal_velocity) in [
            (extremes, rv(i32::MAX, i32::MIN)),
            (extremes, Vec2::ZERO),
            (extremes, rv(i32::MIN + 1, i32::MAX - 1)),
            (rv(-3, 5), rv(4, -6)),
        ] {
            for raw in 0..=Fixed::ONE.raw() {
                let friction = Fixed::from_raw(raw);
                assert_eq!(
                    SoftBody::apply_friction(velocity, normal_velocity, friction),
                    normal_velocity + (velocity - normal_velocity).scale(Fixed::ONE - friction),
                    "{velocity:?} {normal_velocity:?} {friction:?}"
                );
            }
        }
    }

    #[test]
    fn contact_response_matches_full_split_at_saturation_boundaries() {
        let limit = Fixed::from_int(2048).raw();
        let normals = [
            v(0, -1),
            Vec2::new(f(3, 5), f(-4, 5)),
            v(2, 2),
            v(-2, 2) - rv(1, 0),
            // Saturated squared distances can yield oversized radial normals.
            v(180, 180),
        ];
        for (pos, prev) in [
            (Vec2::ZERO, Vec2::ZERO),
            (v(0, 1), Vec2::ZERO),
            (rv(-1, 1), rv(1, -1)),
            (rv(limit, limit), Vec2::ZERO),
            (rv(-limit, limit), Vec2::ZERO),
            (rv(limit + 1, -limit), Vec2::ZERO),
            (v(-1, 2000), Vec2::ZERO),
            (v(-1, 30000), Vec2::ZERO),
            (rv(i32::MIN, i32::MAX), rv(i32::MAX, i32::MIN)),
        ] {
            for normal in normals {
                let signed = f(-1, 3);
                let projected = pos - normal.scale(signed);
                let mut velocity = pos - prev;
                let inward = velocity.dot(normal).min(Fixed::ZERO);
                velocity = velocity - normal.scale(inward);
                let normal_part = normal.scale(velocity.dot(normal));
                let tangent = velocity - normal_part;
                for friction in [Fixed::ZERO, Fixed::from_raw(1), f(1, 2), Fixed::ONE] {
                    let mut body = SoftBody::new(&[pos]);
                    body.prev[0] = prev;
                    body.resolve_contact(0, signed, normal, friction);
                    let expected = normal_part + tangent.scale(Fixed::ONE - friction);
                    assert_eq!(body.pos[0], projected);
                    assert_eq!(
                        body.prev[0],
                        projected - expected,
                        "{pos:?} {prev:?} {normal:?} {friction:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn slope_collision_projects_to_free_side() {
        let slope = CollisionPlane::new(Vec2::ZERO, v(1, -1), Fixed::ZERO).expect("slope");
        let mut body = SoftBody::new(&[Vec2::new(Fixed::from_int(-2), Fixed::from_int(2))]);
        body.step_with_colliders(Vec2::ZERO, Fixed::ONE, 0, &[slope]);
        let signed = (body.positions()[0] - slope.point()).dot(slope.normal());
        assert!(signed >= Fixed::ZERO, "signed {signed:?}");
    }

    #[test]
    fn pinned_particles_ignore_collision_planes() {
        let floor = CollisionPlane::new(v(0, 4), v(0, -1), Fixed::ZERO).expect("floor");
        let mut body = SoftBody::new(&[v(0, 8)]);
        body.pin(0);
        body.step_with_colliders(Vec2::new(Fixed::ZERO, Fixed::ONE), Fixed::ONE, 0, &[floor]);
        assert_eq!(body.positions()[0], v(0, 8));
    }

    #[test]
    fn contact_sensing_reports_fraction_and_mean_normal() {
        let floor = CollisionPlane::new(v(0, 4), v(0, -1), Fixed::ZERO).expect("floor");
        let body = SoftBody::new(&[v(0, 4), v(2, 0)]);
        let sense = body.sense_with_contacts(&[floor]);
        assert_eq!(sense.len(), 7);
        assert_eq!(sense[4], f(1, 2));
        assert_eq!(sense[5], Fixed::ZERO);
        assert_eq!(sense[6], Fixed::from_int(-1));

        let clear = body.sense_with_contacts(&[]);
        assert_eq!(clear[4], Fixed::ZERO);
        assert_eq!(clear[5], Vec2::ZERO.x);
        assert_eq!(clear[6], Vec2::ZERO.y);
    }

    #[test]
    fn contact_sensing_uses_one_quantum_tolerance() {
        let floor = CollisionPlane::new(v(0, 4), v(0, -1), Fixed::ZERO).expect("floor");
        let one_quantum = Fixed::from_raw(1);
        let touching = SoftBody::new(&[Vec2::new(Fixed::ZERO, Fixed::from_int(4) - one_quantum)]);
        assert_eq!(touching.sense_with_contacts(&[floor])[4], Fixed::ONE);
        let separated = SoftBody::new(&[Vec2::new(
            Fixed::ZERO,
            Fixed::from_int(4) - Fixed::from_raw(2),
        )]);
        assert_eq!(separated.sense_with_contacts(&[floor])[4], Fixed::ZERO);
    }

    #[test]
    fn contact_sensing_inserts_three_values_before_strains() {
        let mut body = SoftBody::new(&[v(0, 4), v(4, 4)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(2)));
        let floor = CollisionPlane::new(v(0, 4), v(0, -1), Fixed::ZERO).expect("floor");
        let sense = body.sense_with_contacts(&[floor]);
        assert_eq!(sense.len(), 8);
        assert_eq!(sense[4], Fixed::ONE);
        assert!(sense[7] > Fixed::ZERO, "stretched strain {:?}", sense[7]);
        assert_eq!(body.sense().len(), 5);
    }

    #[test]
    fn contact_policy_actuates_from_contact_fraction() {
        let mut body = SoftBody::new(&[v(0, 4), v(4, 4)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(4)));
        let floor = CollisionPlane::new(v(0, 4), v(0, -1), Fixed::ZERO).expect("floor");
        let inputs = 7 + body.muscle_count();
        let mut weights = vec![Fixed::ZERO; inputs];
        weights[4] = Fixed::ONE;
        let layer = Layer::new(inputs, 1, &weights, &[Fixed::ZERO], Activation::Identity)
            .expect("shape is valid");
        let net = Network::new(inputs, vec![layer]).expect("chain is valid");
        assert!(body.actuate_with_contacts(&net, &[floor]));
        assert_eq!(body.muscles()[0].actuation, Fixed::ONE);
        assert!(!body.actuate(&net));
    }

    #[test]
    fn wrong_contact_policy_shape_is_rejected_without_mutation() {
        let mut body = SoftBody::new(&[v(0, 0), v(4, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(4)));
        let bad_input = constant_network(7, 1, Fixed::ONE);
        let bad_output = constant_network(8, 2, Fixed::ONE);
        assert!(!body.actuate_with_contacts(&bad_input, &[]));
        assert!(!body.actuate_with_contacts(&bad_output, &[]));
        assert_eq!(body.muscles()[0].actuation, Fixed::ZERO);
    }

    #[test]
    fn contact_aware_closed_loop_replay_is_bit_equal() {
        let build = || SoftBody::grid(3, 3, Fixed::from_int(2));
        let (mut a, mut b) = (build(), build());
        let inputs = 7 + a.muscle_count();
        let outputs = a.muscle_count();
        let net = constant_network(inputs, outputs, f(1, 2));
        let gravity = Vec2::new(Fixed::ZERO, f(1, 8));
        let floor = CollisionPlane::new(v(0, 6), v(0, -1), f(1, 4)).expect("floor");
        for _ in 0..32 {
            assert!(a.step_with_contact_policy_and_colliders(&net, gravity, f(9, 10), 4, &[floor]));
            assert!(b.step_with_contact_policy_and_colliders(&net, gravity, f(9, 10), 4, &[floor]));
        }
        assert_eq!(a, b);
        assert_eq!(hash_state(&a), hash_state(&b));
    }

    #[test]
    fn collision_circle_validates_radius_and_clamps_friction() {
        let circle =
            CollisionCircle::new(v(5, 5), Fixed::from_int(3), Fixed::from_int(8)).expect("circle");
        assert_eq!(circle.center(), v(5, 5));
        assert_eq!(circle.radius(), Fixed::from_int(3));
        assert_eq!(circle.friction(), Fixed::ONE);
        assert!(CollisionCircle::new(v(5, 5), Fixed::ZERO, Fixed::ZERO).is_none());
        assert!(CollisionCircle::new(v(5, 5), Fixed::from_int(-1), Fixed::ZERO).is_none());
        let frictionless = CollisionCircle::new(v(5, 5), Fixed::ONE, Fixed::from_int(-2))
            .expect("negative friction clamps");
        assert_eq!(frictionless.friction(), Fixed::ZERO);
    }

    #[test]
    fn circle_collision_projects_radially_outward() {
        let circle =
            CollisionCircle::new(v(5, 5), Fixed::from_int(3), Fixed::ZERO).expect("circle");
        let mut body = SoftBody::new(&[v(7, 5)]);
        body.step_with_shapes(Vec2::ZERO, Fixed::ONE, 0, &[CollisionShape::from(circle)]);
        assert_eq!(body.positions()[0], v(8, 5));
        assert_eq!(body.velocity(0), Some(Vec2::ZERO));
    }

    #[test]
    fn circle_center_fallback_projects_positive_x() {
        let circle =
            CollisionCircle::new(v(5, 5), Fixed::from_int(3), Fixed::ZERO).expect("circle");
        let mut body = SoftBody::new(&[v(5, 5)]);
        body.step_with_shapes(Vec2::ZERO, Fixed::ONE, 0, &[CollisionShape::from(circle)]);
        assert_eq!(body.positions()[0], v(8, 5));
    }

    #[test]
    fn circle_collision_applies_tangential_friction() {
        let circle = CollisionCircle::new(v(5, 5), Fixed::from_int(2), f(1, 2)).expect("circle");
        let mut body = SoftBody::new(&[v(5, 3)]);
        let accel = Vec2::new(Fixed::ONE, Fixed::ONE);
        body.step_with_shapes(accel, Fixed::ONE, 0, &[CollisionShape::from(circle)]);
        let pos = body.positions()[0];
        let distance = (pos - v(5, 5)).len();
        assert!(
            distance >= Fixed::from_int(2) - CONTACT_TOLERANCE,
            "particle remains inside circle: distance raw {}",
            distance.raw()
        );
        let velocity = body.velocity(0).expect("particle exists");
        assert!(velocity.x < Fixed::ONE, "friction did not reduce vx");
        assert!(velocity.y < Fixed::ONE, "friction did not reduce vy");
        assert!(
            velocity.x > Fixed::ZERO,
            "friction removed all tangent motion"
        );
    }

    #[test]
    fn particle_bounds_match_inclusive_ranges_at_raw_limits() {
        let coords = [i32::MIN, i32::MIN + 1, -1, 0, 1, i32::MAX - 1, i32::MAX];
        for (i, &lo) in coords.iter().enumerate() {
            for &hi in &coords[i..] {
                let bounds = ParticleBounds {
                    lo: rv(lo, !hi),
                    hi: rv(hi, !lo),
                };
                for x in coords {
                    for y in coords {
                        assert_eq!(
                            bounds.contains(rv(x, y)),
                            (lo..=hi).contains(&x) && (!hi..=!lo).contains(&y),
                            "lo={lo}, hi={hi}, x={x}, y={y}"
                        );
                    }
                }
            }
        }
    }

    fn chained_projections() -> [CollisionShape; 4] {
        let wall = CollisionPlane::new(v(4, 0), v(1, 0), Fixed::ZERO).expect("wall");
        let post = CollisionCircle::new(v(4, 0), Fixed::from_int(2), Fixed::ZERO).expect("post");
        let rail = CollisionCapsule::new(v(6, -1), v(6, 1), Fixed::from_int(2), Fixed::ZERO)
            .expect("rail");
        let stop = CollisionPlane::new(v(7, 0), v(-1, 0), f(1, 2)).expect("stop");
        [wall.into(), post.into(), rail.into(), stop.into()]
    }

    #[test]
    fn particle_bounds_expand_after_each_projection_in_shape_order() {
        let shapes = chained_projections();
        let mut body = SoftBody::new(&[Vec2::ZERO, v(-1, -1)]);
        body.pin(1);
        let mut expected = body.clone();
        // Individual calls bypass the bounds check. Each shape moves the
        // particle into the next one, outside the original particle box.
        for (shape, x) in shapes.iter().zip([4, 6, 8, 7]) {
            assert!(expected.resolve_shapes(std::slice::from_ref(shape)));
            assert_eq!(expected.positions()[0], v(x, 0));
        }
        assert!(body.resolve_shapes(&shapes));
        assert_eq!(body, expected);
    }

    #[test]
    fn guaranteed_penetrations_match_checked_queries_at_the_radius_cutoff() {
        let limit = Fixed::MAX.sqrt();
        let far = rv(i32::MIN, i32::MAX);
        let friction = f(1, 3);
        let mut initial = SoftBody::new(&[far, v(1, 2), Vec2::ZERO, v(2, 1), far]);
        initial.pin(1);
        initial.prev[4] = Vec2::ZERO;
        for radius in [limit, limit + Fixed::from_raw(1), Fixed::MAX] {
            let circle = CollisionCircle::new(Vec2::ZERO, radius, friction).expect("circle");
            for end in [Vec2::ZERO, v(3, 0), v(0, 3), v(3, 2), rv(i32::MAX, 1)] {
                let rail = CollisionCapsule::new(Vec2::ZERO, end, radius, friction).expect("rail");
                let mut actual = initial.clone();
                let mut expected = initial.clone();
                let mut corrected = false;
                for i in 0..expected.pos.len() {
                    if expected.is_pinned(i) {
                        continue;
                    }
                    let pos = expected.pos[i];
                    let delta = pos - closest_on_segment(rail, pos);
                    let signed = delta.len() - radius;
                    if signed < Fixed::ZERO {
                        let normal = delta.normalize().unwrap_or(v(1, 0));
                        expected.resolve_contact(i, signed, normal, friction);
                        corrected = true;
                    }
                }
                assert_eq!(actual.resolve_shapes(&[rail]), corrected);
                assert_eq!(actual, expected, "{rail:?}");
                if end == Vec2::ZERO {
                    let mut disk = initial.clone();
                    assert_eq!(disk.resolve_shapes(&[circle]), corrected);
                    assert_eq!(disk, expected, "{circle:?}");
                }
            }
        }
    }

    #[test]
    fn coincident_radial_hits_share_geometry_but_keep_distinct_velocities() {
        let radius = Fixed::from_int(190);
        let friction = f(1, 2);
        let circle = CollisionCircle::new(Vec2::ZERO, radius, friction).expect("circle");
        let query = circle_query(circle, ContactKind::Penetration);
        let p = v(1, 0);
        let far = rv(i32::MAX, i32::MIN);
        let mut body = SoftBody::new(&[p, Vec2::ZERO, p, p, far, far]);
        body.pin(1);
        body.prev[2] = v(2, -2);
        body.prev[3] = body.prev[2];
        body.prev[5] = rv(i32::MIN, i32::MAX);
        let mut expected = body.clone();
        for i in [0, 2, 3, 4, 5] {
            let (signed, normal) = query(expected.pos[i]).expect("penetration");
            expected.resolve_contact(i, signed, normal, friction);
        }

        let queries = core::cell::Cell::new(0);
        assert!(
            body.resolve_penetrations::<true, true>(0..6, &mut None, friction, |pos| {
                queries.set(queries.get() + 1);
                query(pos)
            })
        );
        assert_eq!(queries.get(), 2);
        assert_ne!(body.prev[0], body.prev[2]);
        assert_eq!(body, expected);
    }

    #[test]
    fn cached_rail_response_tracks_changes_to_and_from_rest_across_pins() {
        let p = v(1, 0);
        let moving = v(2, -2);
        for friction in [Fixed::ZERO, f(1, 3), f(1, 2), Fixed::ONE] {
            let rail =
                CollisionCapsule::new(v(-300, 0), v(-298, 10), Fixed::from_int(190), friction)
                    .expect("rail");
            let mut body = SoftBody::new(&[p; 11]);
            for i in (1..11).step_by(2) {
                body.pin(i);
            }
            // Movable particles alternate between runs of matching states.
            for i in [0, 6, 8] {
                body.prev[i] = moving;
            }
            let mut expected = body.clone();
            for i in (0..11).step_by(2) {
                let mut single = SoftBody::new(&[p]);
                single.prev[0] = body.prev[i];
                assert!(single.resolve_shapes(&[rail]));
                expected.pos[i] = single.pos[0];
                expected.prev[i] = single.prev[0];
            }
            assert!(body.resolve_shapes(&[rail]));
            assert_eq!(body, expected);
            assert_eq!(body.prev[2], body.pos[2]);
            assert_ne!(body.prev[6], body.pos[6]);
        }
    }

    #[test]
    fn bounds_capture_earlier_projections_before_a_guaranteed_suffix() {
        let radius = Fixed::from_int(190);
        let circle = CollisionCircle::new(Vec2::ZERO, radius, f(1, 2)).expect("circle");
        let stop = CollisionPlane::new(v(180, 0), v(-1, 0), Fixed::ZERO).expect("stop");
        let rail = CollisionCapsule::new(v(160, 1), v(210, 1), radius, f(1, 3)).expect("rail");
        let shapes: [CollisionShape; 4] = [circle.into(), stop.into(), rail.into(), rail.into()];
        let mut body = SoftBody::new(&[v(1, 0); 3]);
        body.pin(1);
        body.prev[2] = v(0, -2);
        let mut expected = body.clone();
        for shape in &shapes {
            expected.resolve_shapes(std::slice::from_ref(shape));
        }
        // Only the first disk puts the particles beyond the stop.
        assert_eq!(expected.pos[0].x, Fixed::from_int(180));
        assert!(body.resolve_shapes(&shapes));
        assert_eq!(body, expected);
    }

    #[test]
    fn repeated_radial_hits_match_isolated_particles() {
        let radius = Fixed::from_int(190);
        let circle = CollisionCircle::new(Vec2::ZERO, radius, f(1, 2)).expect("circle");
        let rail = CollisionCapsule::new(v(-300, 0), v(-250, 50), radius, f(1, 3)).expect("rail");
        let stop = CollisionPlane::new(v(180, 0), v(-1, 0), Fixed::ZERO).expect("stop");
        let shapes: [CollisionShape; 4] = [circle.into(), stop.into(), rail.into(), circle.into()];
        for n in [8, 257] {
            let mut initial = SoftBody::new(&vec![v(1, 0); n]);
            initial.pin(1);
            // Same point, different tangential velocity, then a matching pair.
            initial.prev[3] = v(1, 2);
            initial.prev[4] = v(1, 2);
            initial.pos[5] = rv(i32::MIN, i32::MAX);
            initial.pos[6] = initial.pos[5];
            for count in 1..=shapes.len() {
                let mut body = initial.clone();
                let mut expected = initial.clone();
                // Each independent particle starts with an empty hit cache.
                for i in 0..n {
                    if initial.is_pinned(i) {
                        continue;
                    }
                    let mut single = SoftBody::new(&[initial.pos[i]]);
                    single.prev[0] = initial.prev[i];
                    single.resolve_shapes(&shapes[..count]);
                    expected.pos[i] = single.pos[0];
                    expected.prev[i] = single.prev[0];
                }
                assert!(body.resolve_shapes(&shapes[..count]));
                assert_eq!(body, expected, "particles={n}, shapes={count}");
            }
        }
    }

    #[test]
    fn shared_sweep_restores_order_even_without_a_correction() {
        let a = v(1, 0);
        let b = v(-1, 0);
        let mut body = SoftBody::new(&[a, a, b, a, b, a, v(2, 0), a]);
        // Same slot and point, different velocity. A later duplicate must
        // not overwrite its source before all destinations have been read.
        body.prev[5] = v(1, 2);
        let before = body.clone();
        let floor = CollisionPlane::new(v(0, -1), v(0, 1), Fixed::ZERO).expect("floor");
        assert!(!body.resolve_shared(&[floor], 0..8));
        assert_eq!(body, before);

        let shapes = chained_projections();
        let mut expected = before;
        expected.resolve_shapes(&shapes);
        assert!(body.resolve_shared(&shapes, 0..8));
        assert_eq!(body, expected);
    }

    #[test]
    fn shared_sweep_preserves_interleaved_velocities_at_full_capacity() {
        let first = 300;
        let end = first + OFFSET_CAPACITY;
        let circle =
            CollisionCircle::new(v(300, 0), Fixed::from_int(190), Fixed::ZERO).expect("circle");
        for distinct in [2, 65, OFFSET_CAPACITY] {
            let mut body = SoftBody::new(&vec![Vec2::ZERO; end + 1]);
            // Interleave duplicates, then force slot collisions and finally
            // exercise offset 255 with no duplicates.
            for (i, prev) in body.prev[first..end].iter_mut().enumerate() {
                *prev = rv(0, (i % distinct) as i32);
            }
            let mut expected = body.clone();
            let (signed, normal) =
                circle_query(circle, ContactKind::Penetration)(Vec2::ZERO).expect("penetration");
            for i in first..end {
                expected.resolve_contact(i, signed, normal, Fixed::ZERO);
            }
            assert!(body.resolve_shared(&[circle], first..end));
            assert_eq!(body, expected, "distinct={distinct}");
        }
    }

    #[test]
    fn dense_sweep_matches_one_shape_at_a_time_across_muscle_passes() {
        let radius = Fixed::from_int(190);
        let circle = CollisionCircle::new(v(300, 0), radius, f(1, 2)).expect("circle");
        let rail =
            CollisionCapsule::new(v(-300, 0), v(-250, 50), radius, Fixed::ZERO).expect("rail");
        let first = 300;
        for span in [8, 256, 257] {
            let last = first + span - 1;
            for collapsed in [false, true] {
                let mut body = SoftBody::new(&vec![v(1, 0); last + 2]);
                for i in 0..first {
                    body.pin(i);
                }
                body.pin(last + 1);
                if !collapsed {
                    body.set_position(first + 2, v(-1000, 2));
                }
                body.prev[last] = v(1, 2);
                assert!(body.add_muscle(first, last, Fixed::from_int(2)));
                let mut expected = body.clone();
                let mut shapes = [CollisionShape::from(circle); 9];
                shapes[3] = rail.into();
                shapes[5..].copy_from_slice(&chained_projections());
                body.solve_constraints(3, |b| b.resolve_shapes(&shapes));
                for pass in 0..=3 {
                    if pass > 0 {
                        expected.relax_muscles();
                    }
                    for shape in &shapes {
                        expected.resolve_shapes(std::slice::from_ref(shape));
                    }
                }
                assert_eq!(body, expected, "span={span}, collapsed={collapsed}");
            }
        }
    }

    #[test]
    fn collision_batch_matches_individual_projections_across_pin_changes() {
        let shapes = chained_projections();
        let mut body = SoftBody::new(&[Vec2::ZERO; 5]);
        for mask in 0..32 {
            for i in 0..5 {
                body.set_position(i, v(i as i32 - 4, 0));
                body.prev[i] = v(0, -1);
                if mask & (1 << i) == 0 {
                    body.unpin(i);
                } else {
                    body.pin(i);
                }
            }
            let mut expected = body.clone();
            let mut corrected = false;
            for shape in &shapes {
                corrected |= expected.resolve_shapes(std::slice::from_ref(shape));
            }
            assert_eq!(body.resolve_shapes(&shapes), corrected, "mask {mask}");
            assert_eq!(body, expected, "mask {mask}");
        }
    }

    #[test]
    fn mixed_dense_rail_suffix_matches_individual_projections() {
        let a = v(-1000, -1000);
        let b = v(1000, 1000) + rv(1, 0);
        let rail = |a, b, friction| {
            CollisionShape::from(
                CollisionCapsule::new(a, b, Fixed::from_int(190), friction).expect("rail"),
            )
        };
        let rails = [
            rail(a, b, Fixed::ZERO),
            rail(b, a, f(1, 3)),
            rail(v(0, 1), v(0, 1), f(1, 2)),
            rail(v(3, 0), v(3, 5), Fixed::ONE),
        ];
        let mut prefixed = chained_projections().to_vec();
        prefixed.extend(rails);
        for shapes in [rails.as_slice(), prefixed.as_slice()] {
            for second in [v(1, 2), v(3, -5)] {
                let mut body = SoftBody::new(&[v(1, 2); 9]);
                for i in (0..9).step_by(2) {
                    body.pin(i);
                }
                body.set_position(3, second);
                body.prev[3] = v(-2, 8);
                body.prev[7] = rv(i32::MIN, i32::MAX);
                let mut expected = body.clone();
                for shape in shapes {
                    expected.resolve_shapes(std::slice::from_ref(shape));
                }
                assert!(body.resolve_shapes(shapes));
                assert_eq!(body, expected);
            }
        }
    }

    #[test]
    fn mixed_collision_offsets_cover_the_full_byte_range_and_fallback() {
        let shapes = chained_projections();
        // The absolute indices do not fit in a byte, even for the short span.
        let first = 300;
        for span in [255, 256, 257] {
            let last = first + span - 1;
            let mut body = SoftBody::new(&vec![Vec2::ZERO; last + 2]);
            for i in 0..body.particle_count() {
                if i < first || i > last || i == first + 1 {
                    body.pin(i);
                }
            }
            let mut expected = body.clone();
            for shape in &shapes {
                assert!(expected.resolve_shapes(std::slice::from_ref(shape)));
            }
            assert!(body.resolve_shapes(&shapes));
            assert_eq!(body.positions()[last], v(7, 0));
            assert_eq!(body.positions()[first + 1], Vec2::ZERO);
            assert_eq!(body, expected, "span {span}");
        }
    }

    #[test]
    fn plane_bounds_use_the_deepest_corner_for_each_normal() {
        let points = [v(-2, -2), v(-2, 2), v(2, -2), v(2, 2)];
        let bounds = ParticleBounds::new(&points).expect("nonempty");
        for normal in points {
            for offset in [-3, -2, -1, 0] {
                let point = normal.scale(f(offset, 2));
                let plane = CollisionPlane::new(point, normal, Fixed::ZERO).expect("slope");
                let mut direct = SoftBody::new(&points);
                assert_eq!(
                    bounds.excludes(&plane.into(), ContactKind::Penetration),
                    !direct.resolve_shapes(&[plane])
                );
            }
        }
    }

    #[test]
    fn capsule_box_gap_matches_both_separation_directions() {
        let endpoints = [
            rv(i32::MIN, i32::MAX),
            v(-200, -200),
            v(-1, 0),
            rv(-256, 255),
            Vec2::ZERO,
            rv(255, 256),
            v(0, 1),
            v(200, 200),
            rv(i32::MAX, i32::MIN),
        ];
        let pairs = || {
            endpoints
                .into_iter()
                .flat_map(|a| endpoints.map(|b| (a, b)))
        };
        for (a, b) in pairs() {
            let bounds = ParticleBounds::new(&[a, b]).expect("bounds");
            for (start, end) in pairs() {
                let lo = Vec2::min(start, end);
                let hi = Vec2::max(start, end);
                let gap = Vec2::max(Vec2::ZERO, Vec2::max(lo - bounds.hi, bounds.lo - hi));
                for radius in [Fixed::from_raw(1), Fixed::ONE, Fixed::from_int(190)] {
                    let rail =
                        CollisionCapsule::new(start, end, radius, Fixed::ZERO).expect("rail");
                    for kind in [ContactKind::Penetration, ContactKind::Tactile] {
                        assert_eq!(
                            bounds.excludes(&rail.into(), kind),
                            kind.outside(gap.dot(gap), radius)
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn particle_bounds_respect_quantized_and_saturated_distances() {
        let points = [Vec2::ZERO, v(-2, -1)];
        let bounds = ParticleBounds::new(&points).expect("nonempty");
        for (center, radius, excluded) in [
            (rv(255, 0), Fixed::from_raw(1), false),
            (rv(256, 0), Fixed::from_raw(1), true),
            (v(200, 0), Fixed::from_int(190), false),
            (v(200, 0), Fixed::ONE, true),
        ] {
            let post = CollisionCircle::new(center, radius, Fixed::ZERO).expect("post");
            let rail =
                CollisionCapsule::new(center + v(2, 1), center, radius, Fixed::ZERO).expect("rail");
            for shape in [CollisionShape::from(post), rail.into()] {
                assert_eq!(bounds.excludes(&shape, ContactKind::Penetration), excluded);
                let mut direct = SoftBody::new(&points);
                assert_eq!(direct.resolve_shapes(&[shape]), !excluded);
            }
        }
    }

    #[test]
    fn circle_reach_preserves_rounded_and_saturated_penetrations() {
        let max_length = Fixed::MAX.sqrt();
        for radius in [
            Fixed::from_raw(1),
            Fixed::from_raw(257),
            Fixed::ONE,
            max_length,
            max_length + Fixed::from_raw(1),
            Fixed::MAX,
        ] {
            for center in [Vec2::ZERO, rv(i32::MIN, i32::MAX)] {
                let circle = CollisionCircle::new(center, radius, Fixed::ZERO).expect("circle");
                for pos in [
                    rv(255, 0),
                    rv(0, -256),
                    rv(-257, 1),
                    rv(i32::MAX, i32::MIN),
                    center + Vec2::new(radius, Fixed::ZERO),
                    center - Vec2::new(Fixed::ZERO, radius),
                ] {
                    let mut body = SoftBody::new(&[pos]);
                    let expected = (pos - center).len() < radius;
                    assert_eq!(
                        body.resolve_shapes(&[circle]),
                        expected,
                        "{circle:?} {pos:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn radial_culling_matches_full_distance_at_contact_boundaries() {
        // Check both sides of saturation along one axis and along the
        // diagonal (128² + 128² is one raw unit past Fixed::MAX).
        let limit = Fixed::MAX.sqrt().raw();
        let diagonal = Fixed::from_int(128).raw();
        let components = [
            i32::MIN,
            -limit - 1,
            -limit,
            -diagonal,
            -65537,
            -257,
            0,
            1,
            255,
            256,
            65536,
            1234567,
            diagonal - 1,
            diagonal,
            limit,
            limit + 1,
            i32::MAX,
        ];
        for x in components {
            for y in components {
                let delta = rv(x, y);
                let length = delta.len();
                let normal = delta.normalize().unwrap_or(v(1, 0));
                for radius in [
                    Fixed::from_raw(1),
                    length - Fixed::from_raw(2),
                    length - CONTACT_TOLERANCE,
                    length,
                    length + CONTACT_TOLERANCE,
                    Fixed::MAX,
                ] {
                    if radius <= Fixed::ZERO {
                        continue;
                    }
                    let signed = length - radius;
                    let expected = (signed <= CONTACT_TOLERANCE).then_some((signed, normal));
                    assert_eq!(
                        radial_contact(delta, radius, ContactKind::Tactile),
                        expected,
                        "{delta:?}, {radius:?}"
                    );
                    assert_eq!(
                        radial_contact(delta, radius, ContactKind::Penetration),
                        (signed < Fixed::ZERO).then_some((signed, normal)),
                        "{delta:?}, {radius:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn touching_and_pinned_particles_are_sensed_but_not_corrected() {
        let shapes = [
            CollisionShape::from(CollisionPlane::new(v(0, 1), v(0, 1), Fixed::ONE).expect("plane")),
            CollisionShape::from(
                CollisionCircle::new(Vec2::ZERO, Fixed::ONE, Fixed::ONE).expect("circle"),
            ),
            CollisionShape::from(
                CollisionCapsule::new(v(-1, 0), v(1, 0), Fixed::ONE, Fixed::ONE).expect("capsule"),
            ),
        ];
        for shape in shapes {
            let mut body = SoftBody::new(&[v(0, 1), Vec2::ZERO]);
            body.prev[0] = v(-1, 2);
            body.pin(1);
            let before = body.clone();
            assert_eq!(body.sense_with_shapes(&[shape])[4], Fixed::ONE);
            assert!(!body.resolve_shapes(&[shape]));
            assert_eq!(body, before);
            body.unpin(1);
            assert!(body.resolve_shapes(&[shape]));
            assert_ne!(body.positions()[1], Vec2::ZERO);
        }
    }

    #[test]
    fn radial_sensor_tolerance_does_not_move_separated_particles() {
        let shapes = [
            CollisionShape::from(
                CollisionCircle::new(Vec2::ZERO, Fixed::ONE, Fixed::ZERO).expect("circle"),
            ),
            CollisionShape::from(
                CollisionCapsule::new(v(-1, 0), v(1, 0), Fixed::ONE, Fixed::ZERO).expect("capsule"),
            ),
        ];
        // Q16.16 floors the square and then the root: these lengths are 65537 and 65538.
        let points = [rv(0, 65538), rv(0, 65539)];
        for shape in shapes {
            let mut body = SoftBody::new(&points);
            assert_eq!(body.sense_with_shapes(&[shape])[4], f(1, 2));
            body.step_with_shapes(Vec2::ZERO, Fixed::ONE, 1, &[shape]);
            assert_eq!(body.positions(), &points);
        }
    }

    #[test]
    fn circle_contact_sensing_uses_radial_normal() {
        let circle =
            CollisionCircle::new(v(5, 5), Fixed::from_int(2), Fixed::ZERO).expect("circle");
        let body = SoftBody::new(&[v(7, 5), v(20, 20)]);
        let shapes = [CollisionShape::from(circle)];
        let sense = body.sense_with_shapes(&shapes);
        assert_eq!(sense.len(), 7);
        assert_eq!(sense[4], f(1, 2));
        assert_eq!(sense[5], Fixed::ONE);
        assert_eq!(sense[6], Fixed::ZERO);
    }

    #[test]
    fn collision_capsule_validates_radius_and_clamps_friction() {
        let capsule =
            CollisionCapsule::new(v(1, 2), v(5, 2), Fixed::from_int(2), Fixed::from_int(8))
                .expect("capsule");
        assert_eq!(capsule.a(), v(1, 2));
        assert_eq!(capsule.b(), v(5, 2));
        assert_eq!(capsule.radius(), Fixed::from_int(2));
        assert_eq!(capsule.friction(), Fixed::ONE);
        assert!(CollisionCapsule::new(v(1, 2), v(5, 2), Fixed::ZERO, Fixed::ZERO).is_none());
        assert!(
            CollisionCapsule::new(v(1, 2), v(5, 2), Fixed::from_int(-1), Fixed::ZERO).is_none()
        );
        let frictionless = CollisionCapsule::new(v(1, 2), v(5, 2), Fixed::ONE, Fixed::from_int(-2))
            .expect("negative friction clamps");
        assert_eq!(frictionless.friction(), Fixed::ZERO);
    }

    #[test]
    fn capsule_bounds_match_full_projection_in_both_directions() {
        let segments = [
            (v(0, 0), v(0, 0)),
            (v(-2, 0), v(2, 0)),
            (v(0, -2), v(0, 2)),
            (rv(0, 0), rv(3, 2)),
            (v(-2, 1), v(2, -1)),
            (rv(i32::MIN, 0), rv(i32::MAX, 0)),
            (rv(i32::MIN, i32::MIN), rv(i32::MAX, i32::MAX)),
            (rv(i32::MIN, i32::MAX), rv(i32::MAX, i32::MIN)),
        ];
        let coords = [
            i32::MIN,
            -65539,
            -256,
            -255,
            -1,
            0,
            1,
            255,
            256,
            65538,
            65539,
            i32::MAX,
        ];
        let max_length = Fixed::MAX.sqrt();
        for (start, end) in segments {
            for (a, b) in [(start, end), (end, start)] {
                for radius in [
                    Fixed::from_raw(1),
                    Fixed::ONE,
                    max_length,
                    max_length + Fixed::from_raw(1),
                    Fixed::MAX,
                ] {
                    let capsule =
                        CollisionCapsule::new(a, b, radius, Fixed::ZERO).expect("capsule");
                    for x in coords {
                        for y in coords {
                            let pos = rv(x, y);
                            let closest = closest_on_segment(capsule, pos);
                            let mut body = SoftBody::new(&[pos]);
                            assert_eq!(
                                body.resolve_shapes(&[capsule]),
                                (pos - closest).len() < radius,
                                "{capsule:?}, {pos:?}"
                            );
                            for kind in [ContactKind::Tactile, ContactKind::Penetration] {
                                assert_eq!(
                                    capsule_query(capsule, kind)(pos),
                                    radial_contact(pos - closest, radius, kind),
                                    "{capsule:?}, {pos:?}"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn rail_projection_uses_the_interior_dot_bound_at_the_i64_limit() {
        let max = (1 << 20) - 1;
        for shift in [2, 3] {
            let end = rv(max << shift, -((max - 2) << shift));
            for (a, b) in [(Vec2::ZERO, end), (end, Vec2::ZERO)] {
                let rail = CollisionCapsule::new(a, b, Fixed::ONE, Fixed::ZERO).expect("rail");
                let strip = RailStrip::new(rail, ContactKind::Penetration);
                // At shift 2 the interior numerator nearly fills i64.
                // One more shift needs the wide projection path.
                assert_eq!(strip.projection_shift(), (shift == 2).then_some(shift));
                let project = capsule_projection::<false>(rail, ContactKind::Penetration);
                for pos in [
                    rv(1, 0),
                    end - rv(1, 0),
                    rv(i32::MIN, i32::MAX),
                    rv(i32::MAX, i32::MIN),
                ] {
                    assert_eq!(project(pos), Some(closest_on_segment(rail, pos)));
                }
            }
        }
    }

    #[test]
    fn wide_rail_projection_corrects_both_quotient_errors() {
        // At the dot-product limit, x needs +1 for (3, 1).
        // Increasing the y span by one requires the i128 fallback.
        for end in [rv(i32::MAX, 1), rv(i32::MAX, 2)] {
            for (a, b) in [(Vec2::ZERO, end), (end, Vec2::ZERO)] {
                let rail = CollisionCapsule::new(a, b, Fixed::MAX, Fixed::ZERO).expect("rail");
                let project = capsule_projection::<false>(rail, ContactKind::Penetration);
                for pos in [
                    rv(3, 1),
                    rv(i32::MAX, 0),
                    end - rv(3, 1),
                    end - rv(i32::MAX, 0),
                    rv(i32::MIN, i32::MIN),
                    rv(i32::MAX, i32::MAX),
                ] {
                    assert_eq!(project(pos), Some(closest_on_segment(rail, pos)));
                }
            }
        }
    }

    #[test]
    fn wide_rail_ratio_can_round_above_one_and_preserves_negative_multiples() {
        // One raw dot unit before the end, the Q32 estimate is 2^32 + 1.
        let x = (1 << 30) + 17_379;
        for (end, pos) in [
            (rv(x, 1), rv(x, 0)),
            (rv(-x, -1), rv(-x, 0)),
            (rv(1_073_758_209, 1), rv(1_073_758_209, 0)),
            (rv(-2 * 65_536_001, 2), rv(-65_536_001, 1)),
            (rv(2, -2 * 65_536_001), rv(1, -65_536_001)),
        ] {
            let rail =
                CollisionCapsule::new(Vec2::ZERO, end, Fixed::MAX, Fixed::ZERO).expect("rail");
            let strip = RailStrip::new(rail, ContactKind::Penetration);
            assert!(matches!(strip.projection(), RailProjection::Wide(1..)));
            assert_eq!(
                strip.closest(rail, pos, strip.projection()),
                closest_on_segment(rail, pos)
            );
        }
    }

    #[test]
    fn wide_rail_reciprocal_corrects_nearly_two_lost_q32_units() {
        // Both reciprocal truncation and the high product lose almost a
        // full Q32 unit. The uncorrected x offset is one raw unit short.
        for sign in [-1, 1] {
            let end = rv(sign * 2_126_013_430, 1);
            let pos = rv(sign * 2_125_271_064, 1);
            let rail =
                CollisionCapsule::new(Vec2::ZERO, end, Fixed::ONE, Fixed::ZERO).expect("rail");
            let project = capsule_projection::<false>(rail, ContactKind::Penetration);
            for p in [pos, end - pos, Vec2::ZERO, end] {
                assert_eq!(project(p), Some(closest_on_segment(rail, p)));
            }
        }
    }

    #[test]
    fn reduced_rail_projection_matches_wide_at_scale_and_range_limits() {
        let min = i32::MIN;
        let max = i32::MAX;
        let segments = [
            (rv(-2, 3), rv(1, 1)),
            (v(-7, 5), v(7, -5)),
            (rv(min, min), Vec2::ZERO),
            (rv(min, min), rv(max - 131071, max - 131071)),
            (rv(0, 0), rv(32767, -32766)),
            (rv(0, 0), rv(32768, -32767)),
            (rv(0, 0), rv(1_234_567_891, -345_678_901)),
            (rv(min, min), rv(-1, min + 1)),
            (rv(min, max), rv(max, min)),
        ];
        let coords = [
            min,
            min + 1,
            -65537,
            -3,
            -1,
            0,
            1,
            3,
            65537,
            max - 131072,
            max,
        ];
        for (start, end) in segments {
            for (a, b) in [(start, end), (end, start)] {
                let rail = CollisionCapsule::new(a, b, Fixed::ONE, Fixed::ZERO).expect("rail");
                let strip = RailStrip::new(rail, ContactKind::Penetration);
                let projection = strip.projection();
                for x in coords {
                    for y in coords {
                        let pos = rv(x, y);
                        assert_eq!(
                            strip.closest(rail, pos, projection),
                            closest_on_segment(rail, pos),
                            "{rail:?}, {pos:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn rail_query_keeps_endcaps_and_checks_wrapped_candidates_exactly() {
        let a = rv(i32::MIN, i32::MIN);
        let b = rv(i32::MAX, i32::MAX);
        let far = rv(i32::MIN, i32::MAX);
        for kind in [ContactKind::Tactile, ContactKind::Penetration] {
            for (start, end) in [(a, b), (b, a)] {
                let rail =
                    CollisionCapsule::new(start, end, Fixed::ONE, Fixed::ZERO).expect("rail");
                // The exact cross product has magnitude (2^32 - 1)^2, but
                // its signed residue is small enough to pass the strip.
                assert!(!RailStrip::new(rail, kind).excludes(far));
                let query = capsule_query(rail, kind);
                assert!(query(far).is_none());
                assert!(query(Vec2::ZERO).is_some());
                assert!(query(a).is_some());
                assert!(query(b).is_some());
            }

            let tip = rv(i32::MAX - 512, i32::MIN + 512);
            let rail = CollisionCapsule::new(tip, tip + v(-2, 1), Fixed::ONE, Fixed::ZERO)
                .expect("translated rail");
            let query = capsule_query(rail, kind);
            for pos in [
                tip + rv(256, -256),
                tip + rv(-65536, -65536),
                tip + v(-2, 1),
            ] {
                let nearest = closest_on_segment(rail, pos);
                assert_eq!(query(pos), radial_contact(pos - nearest, rail.radius, kind));
            }
        }
    }

    #[test]
    fn diagonal_strip_keeps_quantized_contacts_inside_the_segment_box() {
        let rail = CollisionCapsule::new(rv(0, 0), rv(1024, 1024), Fixed::from_raw(1), Fixed::ZERO)
            .expect("rail");
        for kind in [ContactKind::Penetration, ContactKind::Tactile] {
            assert!(RailStrip::new(rail, kind).excludes(rv(0, 1024)));
            // Both squared components truncate to zero, even 255 raw units
            // away from the projected point along each axis.
            assert!(capsule_query(rail, kind)(rv(257, 767)).is_some());
        }
        let wider = CollisionCapsule {
            radius: Fixed::from_raw(255),
            ..rail
        };
        // The projection rounds down to (512, 512); length is one raw
        // unit past the radius, so this contact is tactile only.
        let pos = rv(257, 768);
        assert!(capsule_query(wider, ContactKind::Tactile)(pos).is_some());
        assert!(capsule_query(wider, ContactKind::Penetration)(pos).is_none());
    }

    #[test]
    fn diagonal_strip_uses_the_position_after_the_previous_shape() {
        let rail = CollisionCapsule::new(v(0, 0), v(8, 8), Fixed::ONE, Fixed::ZERO).expect("rail");
        let wall = CollisionPlane::new(v(4, 0), v(1, 0), Fixed::ZERO).expect("wall");
        let mut body = SoftBody::new(&[v(0, 4), v(4, 4)]);
        body.pin(1);
        let shapes: [CollisionShape; 2] = [wall.into(), rail.into()];
        assert!(body.resolve_shapes(&shapes));
        assert_eq!(body.positions(), &[v(5, 4), v(4, 4)]);
    }

    #[test]
    fn capsule_collision_projects_perpendicular_from_segment() {
        let capsule = CollisionCapsule::new(v(2, 5), v(8, 5), Fixed::from_int(2), Fixed::ZERO)
            .expect("capsule");
        let mut body = SoftBody::new(&[v(5, 4)]);
        body.step_with_shapes(Vec2::ZERO, Fixed::ONE, 0, &[CollisionShape::from(capsule)]);
        assert_eq!(body.positions()[0], v(5, 3));
        assert_eq!(body.velocity(0), Some(Vec2::ZERO));
    }

    #[test]
    fn capsule_collision_clamps_closest_point_to_endcap() {
        let capsule = CollisionCapsule::new(v(2, 5), v(8, 5), Fixed::from_int(2), Fixed::ZERO)
            .expect("capsule");
        let mut body = SoftBody::new(&[v(9, 5)]);
        body.step_with_shapes(Vec2::ZERO, Fixed::ONE, 0, &[CollisionShape::from(capsule)]);
        assert_eq!(body.positions()[0], v(10, 5));
    }

    #[test]
    fn capsule_centerline_fallback_projects_positive_x() {
        let capsule = CollisionCapsule::new(v(2, 5), v(8, 5), Fixed::from_int(2), Fixed::ZERO)
            .expect("capsule");
        let mut body = SoftBody::new(&[v(5, 5)]);
        body.step_with_shapes(Vec2::ZERO, Fixed::ONE, 0, &[CollisionShape::from(capsule)]);
        assert_eq!(body.positions()[0], v(7, 5));
    }

    #[test]
    fn capsule_projection_preserves_short_segments() {
        let capsule = CollisionCapsule::new(rv(0, 0), rv(3, 0), Fixed::from_int(2), Fixed::ZERO)
            .expect("capsule");
        let mut body = SoftBody::new(&[rv(1, -Fixed::ONE.raw())]);
        body.step_with_shapes(Vec2::ZERO, Fixed::ONE, 0, &[CollisionShape::from(capsule)]);
        assert_eq!(body.positions()[0], rv(1, -2 * Fixed::ONE.raw()));
    }

    #[test]
    fn coincident_capsule_endpoints_behave_like_a_disk() {
        let capsule = CollisionCapsule::new(v(5, 5), v(5, 5), Fixed::from_int(2), Fixed::ZERO)
            .expect("capsule");
        let mut body = SoftBody::new(&[v(6, 5)]);
        body.step_with_shapes(Vec2::ZERO, Fixed::ONE, 0, &[CollisionShape::from(capsule)]);
        assert_eq!(body.positions()[0], v(7, 5));
    }

    #[test]
    fn capsule_collision_applies_tangential_friction() {
        let capsule =
            CollisionCapsule::new(v(0, 5), v(20, 5), Fixed::from_int(2), f(1, 2)).expect("capsule");
        let mut body = SoftBody::new(&[v(5, 4)]);
        body.set_position(0, v(5, 4));
        let pos = body.positions()[0];
        body.prev[0] = pos - Vec2::new(Fixed::from_int(4), Fixed::ZERO);
        body.step_with_shapes(Vec2::ZERO, Fixed::ONE, 0, &[CollisionShape::from(capsule)]);
        let pos = body.positions()[0];
        assert_eq!(pos.y, Fixed::from_int(3));
        assert!(pos.x.abs_diff(Fixed::from_int(9)) <= Fixed::from_raw(4));
        let velocity = body.velocity(0).expect("particle exists");
        assert_eq!(velocity.x, Fixed::from_int(2));
        assert!(velocity.y.abs() <= Fixed::from_raw(8));
    }

    #[test]
    fn capsule_contact_sensing_uses_segment_outward_normal() {
        let capsule = CollisionCapsule::new(v(2, 5), v(8, 5), Fixed::from_int(2), Fixed::ZERO)
            .expect("capsule");
        let body = SoftBody::new(&[v(5, 4), v(20, 20)]);
        let shapes = [CollisionShape::from(capsule)];
        let sense = body.sense_with_shapes(&shapes);
        assert_eq!(sense.len(), 7);
        assert_eq!(sense[4], f(1, 2));
        assert_eq!(sense[5], Fixed::ZERO);
        assert_eq!(sense[6], Fixed::from_int(-1));
    }

    #[test]
    fn capsule_muscle_contact_sensing_uses_endpoint_normal() {
        let capsule = CollisionCapsule::new(v(2, 5), v(8, 5), Fixed::from_int(2), Fixed::ZERO)
            .expect("capsule");
        let mut body = SoftBody::new(&[v(5, 4), v(20, 20)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(15)));
        let shapes = [CollisionShape::from(capsule)];
        let sense = body.sense_with_muscle_contacts(&shapes);
        assert_eq!(sense[8], f(1, 2));
        assert_eq!(sense[9], Fixed::ZERO);
        assert_eq!(sense[10], Fixed::from_int(-1));
    }

    #[test]
    fn pinned_particles_ignore_collision_capsules() {
        let capsule =
            CollisionCapsule::new(v(0, 0), v(4, 0), Fixed::ONE, Fixed::ZERO).expect("capsule");
        let mut body = SoftBody::new(&[Vec2::ZERO]);
        body.pin(0);
        body.step_with_shapes(Vec2::ZERO, Fixed::ONE, 2, &[CollisionShape::from(capsule)]);
        assert_eq!(body.positions()[0], Vec2::ZERO);
    }

    #[test]
    fn plane_wrapped_as_shape_matches_plane_step_bit_exactly() {
        let build = || SoftBody::grid(3, 2, Fixed::from_int(2));
        let (mut planes_only, mut mixed) = (build(), build());
        let floor = CollisionPlane::new(v(0, 6), v(0, -1), f(1, 4)).expect("floor");
        let shapes = [CollisionShape::from(floor)];
        for _ in 0..16 {
            planes_only.step_with_colliders(v(0, 1), f(9, 10), 3, &[floor]);
            mixed.step_with_shapes(v(0, 1), f(9, 10), 3, &shapes);
        }
        assert_eq!(planes_only, mixed);
        assert_eq!(hash_state(&planes_only), hash_state(&mixed));
    }

    #[test]
    fn pinned_particles_ignore_collision_circles() {
        let circle =
            CollisionCircle::new(v(0, 0), Fixed::from_int(4), Fixed::ZERO).expect("circle");
        let mut body = SoftBody::new(&[Vec2::ZERO]);
        body.pin(0);
        body.step_with_shapes(Vec2::ZERO, Fixed::ONE, 2, &[CollisionShape::from(circle)]);
        assert_eq!(body.positions()[0], Vec2::ZERO);
    }

    #[test]
    fn mixed_shape_contact_policy_is_bit_equal_across_replays() {
        let build = || SoftBody::grid(3, 3, Fixed::from_int(2));
        let (mut a, mut b) = (build(), build());
        let inputs = 7 + a.muscle_count();
        let outputs = a.muscle_count();
        let policy = constant_network(inputs, outputs, f(1, 2));
        let floor = CollisionPlane::new(v(0, 8), v(0, -1), f(1, 4)).expect("floor");
        let post = CollisionCircle::new(v(3, 5), Fixed::ONE, f(1, 2)).expect("circle");
        let rail = CollisionCapsule::new(v(1, 7), v(5, 7), Fixed::ONE, f(1, 3)).expect("capsule");
        let shapes = [
            CollisionShape::from(floor),
            CollisionShape::from(post),
            CollisionShape::from(rail),
        ];
        for _ in 0..32 {
            assert!(a.step_with_contact_policy_and_shapes(&policy, v(0, 1), f(9, 10), 4, &shapes));
            assert!(b.step_with_contact_policy_and_shapes(&policy, v(0, 1), f(9, 10), 4, &shapes));
        }
        assert_eq!(a, b);
        assert_eq!(hash_state(&a), hash_state(&b));
    }

    #[test]
    fn legacy_policy_can_step_against_mixed_shapes() {
        let mut body = SoftBody::new(&[Vec2::ZERO, v(4, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(4)));
        let inputs = 4 + body.muscle_count();
        let policy = constant_network(inputs, body.muscle_count(), f(1, 2));
        let floor = CollisionPlane::new(v(0, 8), v(0, -1), Fixed::ZERO).expect("floor");
        let post = CollisionCircle::new(v(2, 4), Fixed::ONE, Fixed::ZERO).expect("circle");
        let shapes = [CollisionShape::from(floor), CollisionShape::from(post)];
        assert!(body.step_with_policy_and_shapes(&policy, v(0, 1), Fixed::ONE, 1, &shapes));
        assert!(body.muscles()[0].actuation > Fixed::ZERO);
    }

    #[test]
    fn muscle_contact_sensing_reports_endpoint_fraction_and_normal() {
        let floor = CollisionPlane::new(v(0, 4), v(0, -1), Fixed::ZERO).expect("floor");
        let mut body = SoftBody::new(&[v(0, 4), v(4, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(4)));
        let shapes = [CollisionShape::from(floor)];
        let sense = body.sense_with_muscle_contacts(&shapes);
        assert_eq!(sense.len(), 11);
        assert_eq!(sense[4], f(1, 2));
        assert_eq!(sense[8], f(1, 2));
        assert_eq!(sense[9], Fixed::ZERO);
        assert_eq!(sense[10], Fixed::from_int(-1));
    }

    #[test]
    fn muscle_contact_sensing_uses_shape_radial_normal() {
        let circle =
            CollisionCircle::new(v(5, 5), Fixed::from_int(2), Fixed::ZERO).expect("circle");
        let mut body = SoftBody::new(&[v(7, 5), v(20, 20)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(13)));
        let shapes = [CollisionShape::from(circle)];
        let sense = body.sense_with_muscle_contacts(&shapes);
        assert_eq!(sense[8], f(1, 2));
        assert_eq!(sense[9], Fixed::ONE);
        assert_eq!(sense[10], Fixed::ZERO);
    }

    #[test]
    fn contact_means_match_wide_division_at_the_hit_count_cutoff() {
        let limit = u32::MAX as i128;
        for touches in [
            1,
            2,
            3,
            limit - 1,
            limit,
            limit + 1,
            limit + 2,
            1_i128 << 64,
        ] {
            let hits = ParticleContacts {
                normal_x: i32::MIN as i128 * touches + 1,
                normal_y: i32::MAX as i128 * touches - 1,
                touches,
            };
            let (fraction, normal) =
                ParticleContacts::summarize([hits, ParticleContacts::default()])
                    .expect("nonempty hits");
            assert_eq!(fraction, f(1, 2));
            assert_eq!(normal.x.raw() as i128, hits.normal_x / touches);
            assert_eq!(normal.y.raw() as i128, hits.normal_y / touches);
        }
    }

    #[test]
    fn local_touch_survives_a_global_fraction_rounded_to_zero() {
        let mut body = SoftBody::new(&vec![v(0, 2); 65_537]);
        body.set_position(0, Vec2::ZERO);
        assert!(body.add_muscle(0, 1, Fixed::ONE));
        let floor = CollisionPlane::new(Vec2::ZERO, v(0, 1), Fixed::ZERO).expect("floor");
        let shapes = [CollisionShape::from(floor)];
        let touching = body.sense_with_muscle_contacts(&shapes);
        assert_eq!(touching[4], Fixed::ZERO);
        assert_eq!(
            &touching[7..],
            &[Fixed::ONE, f(1, 2), Fixed::ZERO, Fixed::ONE]
        );

        body.set_position(0, v(0, 4));
        let airborne = body.sense_with_muscle_contacts(&shapes);
        assert_eq!(airborne, body.sense_with_muscle_contacts(&[]));
        assert_eq!(
            &airborne[7..],
            &[Fixed::ONE, Fixed::ZERO, Fixed::ZERO, Fixed::ZERO]
        );
    }

    #[test]
    fn global_contacts_match_particle_scan_across_batch_boundaries() {
        let plane = CollisionPlane::new(rv(-1, 0), v(1, 0), Fixed::ZERO).expect("plane");
        let circle = CollisionCircle::new(v(1, 0), Fixed::ONE, Fixed::ZERO).expect("circle");
        let rail =
            CollisionCapsule::new(v(2, -2), v(6, 2), Fixed::ONE, Fixed::ZERO).expect("diagonal");
        let far = CollisionShape::from(
            CollisionCircle::new(v(100, 0), Fixed::ONE, Fixed::ZERO).expect("far"),
        );
        let shapes: [CollisionShape; 6] = [
            far,
            circle.into(),
            rail.into(),
            plane.into(),
            circle.into(),
            far,
        ];
        let mut points = [v(20, 20); 129];
        // Duplicate hits on the same particle count once for the fraction,
        // but each contributes to the mean normal, including on pinned points.
        points[0] = v(4, 0);
        points[63] = Vec2::ZERO;
        points[64] = v(2, 0);
        points[127] = rv(i32::MIN, i32::MAX);
        points[128] = v(5, 1);
        for n in [0, 1, 2, 63, 64, 65, 127, 128, 129] {
            let mut body = SoftBody::new(&points[..n]);
            if n >= 64 {
                body.pin(63);
            }
            for obstacles in [
                &shapes[..0],
                &shapes[..3],
                &shapes[..4],
                &shapes,
                &[far; 4],
                &[plane.into(); 4],
            ] {
                let expected = ParticleContacts::summarize(
                    points[..n]
                        .iter()
                        .map(|&p| ParticleContacts::at(p, obstacles)),
                );
                assert_eq!(ParticleContacts::global(&points[..n], obstacles), expected);
                let (fraction, normal) = expected.unwrap_or_default();
                assert_eq!(
                    &body.sense_with_shapes(obstacles)[4..7],
                    &[fraction, normal.x, normal.y]
                );
            }
        }
    }

    #[test]
    fn guaranteed_touches_match_single_particle_queries_at_the_tolerance_cutoff() {
        let cutoff = Fixed::MAX.sqrt() - CONTACT_TOLERANCE;
        let mut points = [v(3, -1); 65];
        points[0] = Vec2::ZERO;
        points[1] = rv(1, -1);
        points[63] = rv(i32::MIN, i32::MAX);
        points[64] = rv(i32::MAX, i32::MIN);
        let mut body = SoftBody::new(&points);
        body.pin(63);
        for radius in [cutoff - Fixed::from_raw(1), cutoff, Fixed::MAX] {
            let circle = CollisionCircle::new(Vec2::ZERO, radius, Fixed::ZERO).expect("circle");
            let rail = |a, b| CollisionCapsule::new(a, b, radius, Fixed::ZERO).expect("rail");
            let shapes: [CollisionShape; 4] = [
                circle.into(),
                rail(v(4, 2), Vec2::ZERO).into(),
                rail(Vec2::ZERO, v(0, 1)).into(),
                rail(Vec2::ZERO, rv(i32::MAX, 1)).into(),
            ];
            let expected: Vec<_> = points
                .iter()
                .map(|&p| ParticleContacts::at(p, &shapes))
                .collect();
            let actual = ParticleContacts::distributed(body.positions(), &shapes);
            assert_eq!(actual.len(), points.len());
            for (a, b) in actual.iter().zip(&expected) {
                assert_eq!(
                    (a.touches, a.normal_x, a.normal_y),
                    (b.touches, b.normal_x, b.normal_y)
                );
            }
            assert_eq!(
                ParticleContacts::global(body.positions(), &shapes),
                ParticleContacts::summarize(expected)
            );
        }
    }

    #[test]
    fn distributed_bounds_keep_tactile_only_hits_and_skip_distant_shapes() {
        let points = [Vec2::ZERO, v(0, 2)];
        let mut body = SoftBody::new(&points);
        assert!(body.add_muscle(0, 1, Fixed::from_int(2)));
        body.pin(0);
        let far = CollisionShape::from(
            CollisionCircle::new(v(30, 30), Fixed::ONE, Fixed::ZERO).expect("far"),
        );
        assert!(ParticleContacts::distributed(&points, &[far; 4]).is_empty());
        let between = CollisionShape::from(
            CollisionCircle::new(v(0, 1), f(1, 2), Fixed::ZERO).expect("between"),
        );
        // Inside the batch bounds, but neither particle touches it.
        assert!(ParticleContacts::distributed(&points, &[between; 4]).is_empty());
        let plane = CollisionPlane::new(rv(-1, 0), v(1, 0), Fixed::ZERO).expect("plane");
        let center = rv(0, -65538);
        let post = CollisionCircle::new(center, Fixed::ONE, Fixed::ZERO).expect("post");
        let rail = CollisionCapsule::new(center, v(1, -2), Fixed::ONE, Fixed::ZERO).expect("rail");
        let tiny = CollisionCircle::new(rv(255, 0), Fixed::from_raw(1), Fixed::ZERO).expect("tiny");
        let large = CollisionCircle::new(v(200, 0), Fixed::MAX.sqrt(), Fixed::ZERO).expect("large");
        for shape in [
            CollisionShape::from(plane),
            post.into(),
            rail.into(),
            tiny.into(),
            large.into(),
        ] {
            let expected = body.sense_with_muscle_contacts(&[shape]);
            assert_ne!(expected[8], Fixed::ZERO);
            assert_eq!(
                body.sense_with_muscle_contacts(&[far, shape, far, far]),
                expected,
                "{shape:?}"
            );
        }
    }

    #[test]
    fn shared_endpoint_contacts_match_separate_particle_pairs() {
        let points = [v(0, 0), v(2, 0), v(8, -5), v(0, 3)];
        let mut body = SoftBody::new(&points);
        let floor = CollisionPlane::new(v(0, 0), v(0, -1), Fixed::ZERO).expect("floor");
        let post = CollisionCircle::new(v(1, 2), Fixed::from_int(3), Fixed::ZERO).expect("post");
        let rail =
            CollisionCapsule::new(v(0, -1), v(0, -3), Fixed::ONE, Fixed::ZERO).expect("rail");
        let shapes: [CollisionShape; 4] = [floor.into(), post.into(), rail.into(), post.into()];
        assert_eq!(
            body.sense_with_muscle_contacts(&shapes),
            body.sense_with_shapes(&shapes)
        );
        for (a, b) in [(0, 1), (1, 0), (2, 0), (1, 2)] {
            assert!(body.add_muscle(a, b, Fixed::ONE));
        }
        for count in 0..=shapes.len() {
            let shapes = &shapes[..count];
            let global = body.sense_with_shapes(shapes);
            let mut expected = global[..7].to_vec();
            for (muscle, &strain) in body.muscles().iter().zip(&global[7..]) {
                let pair = SoftBody::new(&[points[muscle.a], points[muscle.b]]);
                expected.push(strain);
                expected.extend_from_slice(&pair.sense_with_shapes(shapes)[4..7]);
            }
            let actual = body.sense_with_muscle_contacts(shapes);
            assert_eq!(actual, expected);
        }

        body.muscles_mut()[0].b = usize::MAX;
        let actual = body.sense_with_muscle_contacts(&shapes);
        let one = SoftBody::new(&points[..1]).sense_with_shapes(&shapes);
        assert_eq!(actual[8], f(1, 2));
        assert_eq!(&actual[9..11], &one[5..7]);
    }

    #[test]
    fn muscle_contact_policy_actuates_from_the_touching_muscle() {
        let floor = CollisionPlane::new(v(0, 4), v(0, -1), Fixed::ZERO).expect("floor");
        let mut body = SoftBody::new(&[v(0, 4), v(4, 4), v(8, 0), v(12, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(4)));
        assert!(body.add_muscle(2, 3, Fixed::from_int(4)));
        let inputs = 7 + 4 * body.muscle_count();
        let outputs = body.muscle_count();
        let mut weights = vec![Fixed::ZERO; inputs * outputs];
        weights[8] = Fixed::ONE;
        weights[inputs + 12] = Fixed::ONE;
        let layer = Layer::new(
            inputs,
            outputs,
            &weights,
            &vec![Fixed::ZERO; outputs],
            Activation::Identity,
        )
        .expect("shape is valid");
        let policy = Network::new(inputs, vec![layer]).expect("chain is valid");
        let shapes = [CollisionShape::from(floor)];
        assert!(body.actuate_with_muscle_contacts(&policy, &shapes));
        assert_eq!(body.muscles()[0].actuation, Fixed::ONE);
        assert_eq!(body.muscles()[1].actuation, Fixed::ZERO);
    }

    #[test]
    fn wrong_muscle_contact_policy_shape_is_rejected_without_mutation() {
        let mut body = SoftBody::new(&[Vec2::ZERO, v(4, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(4)));
        assert!(!body.actuate_with_muscle_contacts(&constant_network(10, 1, Fixed::ONE), &[]));
        assert!(!body.actuate_with_muscle_contacts(&constant_network(11, 2, Fixed::ONE), &[]));
        assert_eq!(body.muscles()[0].actuation, Fixed::ZERO);
    }

    #[test]
    fn muscle_contact_closed_loop_replay_is_bit_equal() {
        let build = || SoftBody::grid(3, 3, Fixed::from_int(2));
        let (mut a, mut b) = (build(), build());
        let inputs = 7 + 4 * a.muscle_count();
        let outputs = a.muscle_count();
        let policy = constant_network(inputs, outputs, f(1, 2));
        let floor = CollisionPlane::new(v(0, 8), v(0, -1), f(1, 4)).expect("floor");
        let post = CollisionCircle::new(v(3, 5), Fixed::ONE, f(1, 2)).expect("circle");
        let rail = CollisionCapsule::new(v(1, 7), v(5, 7), Fixed::ONE, f(1, 3)).expect("capsule");
        let shapes = [
            CollisionShape::from(floor),
            CollisionShape::from(post),
            CollisionShape::from(rail),
        ];
        for _ in 0..32 {
            assert!(a.step_with_muscle_contact_policy_and_shapes(
                &policy,
                v(0, 1),
                f(9, 10),
                4,
                &shapes
            ));
            assert!(b.step_with_muscle_contact_policy_and_shapes(
                &policy,
                v(0, 1),
                f(9, 10),
                4,
                &shapes
            ));
        }
        assert_eq!(a, b);
        assert_eq!(hash_state(&a), hash_state(&b));
    }

    #[test]
    fn wrong_shape_policy_shape_is_rejected_without_mutation() {
        let mut body = SoftBody::new(&[Vec2::ZERO, v(4, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(4)));
        assert!(!body.actuate_with_shapes(&constant_network(7, 1, Fixed::ONE), &[]));
        assert!(!body.actuate_with_shapes(&constant_network(8, 2, Fixed::ONE), &[]));
        assert_eq!(body.muscles()[0].actuation, Fixed::ZERO);
    }

    #[test]
    fn empty_collision_list_matches_legacy_step_bit_exactly() {
        let build = || SoftBody::grid(3, 2, Fixed::from_int(2));
        let (mut legacy, mut explicit) = (build(), build());
        let gravity = Vec2::new(Fixed::ZERO, f(1, 8));
        for _ in 0..16 {
            legacy.step(gravity, f(9, 10), 4);
            explicit.step_with_colliders(gravity, f(9, 10), 4, &[]);
        }
        assert_eq!(legacy, explicit);
        assert_eq!(hash_state(&legacy), hash_state(&explicit));
    }

    #[test]
    fn colliding_closed_loop_replay_is_bit_equal() {
        let build = || {
            let mut body = SoftBody::grid(3, 3, Fixed::from_int(2));
            body.pin(0);
            body.pin(2);
            body
        };
        let (mut a, mut b) = (build(), build());
        let inputs = 4 + a.muscle_count();
        let outputs = a.muscle_count();
        let net = constant_network(inputs, outputs, f(1, 2));
        let gravity = Vec2::new(Fixed::ZERO, f(1, 8));
        let floor = CollisionPlane::new(v(0, 6), v(0, -1), f(1, 4)).expect("floor");
        for _ in 0..32 {
            assert!(a.step_with_policy_and_colliders(&net, gravity, f(9, 10), 4, &[floor]));
            assert!(b.step_with_policy_and_colliders(&net, gravity, f(9, 10), 4, &[floor]));
        }
        assert_eq!(a, b);
        assert_eq!(hash_state(&a), hash_state(&b));
        assert!(
            a.positions()
                .iter()
                .all(|&p| (p - floor.point()).dot(floor.normal()) >= Fixed::ZERO),
            "all particles remain on the free side"
        );
    }

    #[test]
    fn deterministic_closed_loop_replay_is_bit_equal() {
        let build = || {
            let mut body = SoftBody::grid(3, 3, Fixed::from_int(2));
            body.pin(0);
            body.pin(2);
            body
        };
        let (mut a, mut b) = (build(), build());
        let inputs = 4 + a.muscle_count();
        let outputs = a.muscle_count();
        let net = constant_network(inputs, outputs, f(1, 2));
        let gravity = Vec2::new(Fixed::ZERO, f(1, 8));
        for _ in 0..32 {
            assert!(a.step_with_policy(&net, gravity, f(9, 10), 4));
            assert!(b.step_with_policy(&net, gravity, f(9, 10), 4));
        }
        assert_eq!(a, b);
        assert_eq!(hash_state(&a), hash_state(&b));
    }

    #[test]
    fn hash_covers_positions_and_actuation() {
        let mut body = SoftBody::new(&[v(0, 0), v(4, 0)]);
        assert!(body.add_muscle(0, 1, Fixed::from_int(4)));
        let baseline = hash_state(&body);
        body.muscles_mut()[0].actuation = Fixed::ONE;
        assert_ne!(hash_state(&body), baseline);
        body.set_position(1, v(5, 0));
        assert_ne!(hash_state(&body), baseline);
    }
}
