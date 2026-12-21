//! Neural surrogate soft-body physics for real-time gameplay.
//!
//! This is the presentation-side counterpart of `izanagi_kit::softbody`: a
//! small mass–spring soft body whose muscles are driven by a feed-forward
//! neural network. It uses `f32`, so it is smooth and convenient for gameplay
//! and rendering but belongs on the engine's non-replay side of the
//! determinism boundary. If the result must replay bit-identically across
//! machines, use `izanagi_kit::softbody` instead and mirror its positions here.
//!
//! The controller interface intentionally matches the kit's: sensors are
//! centroid x/y, mean velocity x/y, then one strain per muscle in insertion
//! order. A valid policy has `4 + muscle_count` inputs and `muscle_count`
//! tanh-like outputs. Positive output contracts a muscle; negative output
//! relaxes it. Static [`CollisionPlane`] half-spaces provide floors, walls
//! and slopes, while [`CollisionCircle`] covers solid disks and
//! [`CollisionCapsule`] covers finite rods and rounded platforms; mixed
//! environments use [`CollisionShape`]. Contact-aware control is opt-in through
//! [`SoftBody::sense_with_contacts`]
//! and [`SoftBody::actuate_with_contacts`], leaving the original sensor width
//! unchanged. Distributed tactile control is available through
//! [`SoftBody::sense_with_muscle_contacts`]: after the same seven global
//! values, each muscle contributes strain, endpoint contact fraction, and
//! endpoint mean contact normal x/y, for `7 + 4 × muscle_count` inputs.
//!
//! ```rust
//! use izanagi::softbody::{Activation, NeuralLayer, NeuralNetwork, SoftBody};
//! use izanagi::Vec2;
//!
//! let mut body = SoftBody::new(&[Vec2::new(0.0, 0.0), Vec2::new(40.0, 0.0)]);
//! body.add_muscle(0, 1, 40.0);
//! let layer = NeuralLayer::new(5, 1, &[0.0; 5], &[1.0], Activation::Tanh)
//!     .expect("valid layer");
//! let policy = NeuralNetwork::new(5, vec![layer]).expect("valid network");
//! assert!(body.step_with_policy(&policy, 1.0 / 60.0, Vec2::ZERO));
//! ```

use crate::math::Vec2;

// Small fixed contact envelope for normalized-plane rounding. It is not a
// gameplay tuning parameter; at one ten-thousandth of a world unit it only
// covers projection precision and sub-pixel proximity.
const CONTACT_TOLERANCE: f32 = 1e-4;

/// Activation applied to each neuron output.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Activation {
    /// Leave the affine value unchanged.
    Identity,
    /// Hyperbolic tangent, bounded to `[-1, 1]`.
    Tanh,
    /// Rectified linear unit.
    Relu,
}

impl Activation {
    /// Apply the activation to one affine neuron value.
    pub fn apply(self, x: f32) -> f32 {
        match self {
            Activation::Identity => x,
            Activation::Tanh => x.tanh(),
            Activation::Relu => x.max(0.0),
        }
    }
}

/// One dense neural-network layer with row-major weights.
#[derive(Clone, Debug, PartialEq)]
pub struct NeuralLayer {
    inputs: usize,
    outputs: usize,
    weights: Vec<f32>,
    active: Vec<std::ops::Range<usize>>,
    biases: Vec<f32>,
    activation: Activation,
}

impl NeuralLayer {
    /// Construct a dense layer, or return `None` when the lengths do not match
    /// the declared `inputs × outputs` shape.
    pub fn new(
        inputs: usize,
        outputs: usize,
        weights: &[f32],
        biases: &[f32],
        activation: Activation,
    ) -> Option<NeuralLayer> {
        if weights.len() != inputs.saturating_mul(outputs) || biases.len() != outputs {
            return None;
        }
        Some(NeuralLayer {
            inputs,
            outputs,
            weights: weights.to_vec(),
            active: Self::active_ranges(inputs, weights),
            biases: biases.to_vec(),
            activation,
        })
    }

    // A tactile policy often reads only one muscle's block per row. Keep
    // the dense weights authoritative and trim just the outer zero runs.
    fn active_ranges(inputs: usize, weights: &[f32]) -> Vec<std::ops::Range<usize>> {
        // For short rows the range lookup can cost more than the dot product.
        if inputs < 8 {
            return Vec::new();
        }
        let rows = weights.chunks_exact(inputs);
        if rows
            .clone()
            .all(|row| row[0] != 0.0 && row[inputs - 1] != 0.0)
        {
            return Vec::new();
        }
        rows.map(|row| {
            let Some(start) = row.iter().position(|&w| w != 0.0) else {
                return 0..0;
            };
            let trailing = row.iter().rev().take_while(|&&w| w == 0.0).count();
            start..inputs - trailing
        })
        .collect()
    }

    /// Number of input values consumed.
    pub fn inputs(&self) -> usize {
        self.inputs
    }

    /// Number of output values produced.
    pub fn outputs(&self) -> usize {
        self.outputs
    }

    /// Row-major weight matrix.
    pub fn weights(&self) -> &[f32] {
        &self.weights
    }

    /// One bias per output neuron.
    pub fn biases(&self) -> &[f32] {
        &self.biases
    }

    /// Activation applied after the affine transform.
    pub fn activation(&self) -> Activation {
        self.activation
    }

    /// Evaluate the layer, or return `None` for an input-width mismatch.
    pub fn eval(&self, input: &[f32]) -> Option<Vec<f32>> {
        if input.len() != self.inputs {
            return None;
        }
        let mut out = Vec::with_capacity(self.outputs);
        // Zero times a non-finite input is NaN. Adding a zero product
        // can also flip a negative-zero bias to positive zero.
        let trim = !self.active.is_empty() && input.iter().all(|x| x.is_finite());
        for (o, &bias) in self.biases.iter().enumerate() {
            let mut sum = bias;
            let range = if trim && bias.to_bits() != (-0.0_f32).to_bits() {
                self.active[o].clone()
            } else {
                0..self.inputs
            };
            let base = o * self.inputs;
            let weights = &self.weights[base + range.start..base + range.end];
            for (&w, &x) in weights.iter().zip(&input[range]) {
                sum += w * x;
            }
            out.push(self.activation.apply(sum));
        }
        Some(out)
    }
}

/// A feed-forward neural network made of dense layers.
#[derive(Clone, Debug, PartialEq)]
pub struct NeuralNetwork {
    input_width: usize,
    layers: Vec<NeuralLayer>,
}

impl NeuralNetwork {
    /// Construct a network, or return `None` when adjacent layer shapes do not
    /// connect.
    pub fn new(input_width: usize, layers: Vec<NeuralLayer>) -> Option<NeuralNetwork> {
        let mut width = input_width;
        for layer in &layers {
            if layer.inputs() != width {
                return None;
            }
            width = layer.outputs();
        }
        Some(NeuralNetwork {
            input_width,
            layers,
        })
    }

    /// Number of inputs consumed by the first layer.
    pub fn input_width(&self) -> usize {
        self.input_width
    }

    /// Number of outputs produced by the last layer.
    pub fn output_width(&self) -> usize {
        self.layers
            .last()
            .map_or(self.input_width, NeuralLayer::outputs)
    }

    /// Number of dense layers.
    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }

    /// Layers in evaluation order.
    pub fn layers(&self) -> &[NeuralLayer] {
        &self.layers
    }

    /// Total weight and bias count.
    pub fn parameter_count(&self) -> usize {
        self.layers
            .iter()
            .map(|layer| layer.weights().len() + layer.biases().len())
            .sum()
    }

    /// Evaluate the network, or return `None` for an input-width mismatch.
    pub fn eval(&self, input: &[f32]) -> Option<Vec<f32>> {
        if input.len() != self.input_width {
            return None;
        }
        let Some((first, rest)) = self.layers.split_first() else {
            return Some(input.to_vec());
        };
        let mut values = first.eval(input)?;
        for layer in rest {
            values = layer.eval(&values)?;
        }
        Some(values)
    }
}

/// A static half-plane collider for soft-body particles.
///
/// `normal` points into the free (non-solid) side and is normalized at
/// construction. Penetrating particles are projected onto the plane, inward
/// normal velocity is removed, and tangential velocity is scaled by
/// `1 − friction`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CollisionPlane {
    point: Vec2,
    normal: Vec2,
    friction: f32,
}

impl CollisionPlane {
    /// Construct a plane, or return `None` for a zero/non-finite normal or
    /// non-finite friction. `friction` is clamped to `[0, 1]`.
    pub fn new(point: Vec2, normal: Vec2, friction: f32) -> Option<CollisionPlane> {
        let len = normal.len();
        if len <= 1e-6 || !len.is_finite() || !friction.is_finite() {
            return None;
        }
        Some(CollisionPlane {
            point,
            normal: normal / len,
            friction: friction.clamp(0.0, 1.0),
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
    pub fn friction(&self) -> f32 {
        self.friction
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
    radius: f32,
    friction: f32,
}

impl CollisionCircle {
    /// Construct a circle, or return `None` for a non-positive/non-finite
    /// radius or non-finite center/friction. `friction` is clamped to `[0, 1]`.
    pub fn new(center: Vec2, radius: f32, friction: f32) -> Option<CollisionCircle> {
        if radius <= 0.0
            || !radius.is_finite()
            || !center.x.is_finite()
            || !center.y.is_finite()
            || !friction.is_finite()
        {
            return None;
        }
        Some(CollisionCircle {
            center,
            radius,
            friction: friction.clamp(0.0, 1.0),
        })
    }

    /// Circle center.
    pub fn center(&self) -> Vec2 {
        self.center
    }

    /// Solid radius.
    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// Tangential velocity fraction removed on contact, in `[0, 1]`.
    pub fn friction(&self) -> f32 {
        self.friction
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
    radius: f32,
    friction: f32,
}

impl CollisionCapsule {
    /// Construct a capsule, or return `None` for a non-positive/non-finite
    /// radius or non-finite endpoints/friction. `friction` is clamped to
    /// `[0, 1]`.
    pub fn new(a: Vec2, b: Vec2, radius: f32, friction: f32) -> Option<CollisionCapsule> {
        if radius <= 0.0
            || !radius.is_finite()
            || !a.x.is_finite()
            || !a.y.is_finite()
            || !b.x.is_finite()
            || !b.y.is_finite()
            || !friction.is_finite()
        {
            return None;
        }
        Some(CollisionCapsule {
            a,
            b,
            radius,
            friction: friction.clamp(0.0, 1.0),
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
    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// Tangential velocity fraction removed on contact, in `[0, 1]`.
    pub fn friction(&self) -> f32 {
        self.friction
    }
}

/// A static collision shape in a mixed soft-body environment. Input slice
/// order is the collision resolution order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CollisionShape {
    /// Static half-space such as a floor, wall or slope.
    Plane(CollisionPlane),
    /// Static solid disk such as a post, rock or rounded obstacle.
    Circle(CollisionCircle),
    /// Static solid swept disk such as a finite rod or rounded platform.
    Capsule(CollisionCapsule),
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

/// One actuated spring between two particles.
///
/// Positive `actuation` contracts the spring, negative actuation relaxes it.
/// `actuation_scale` is the maximum fractional rest-length change at full
/// actuation. `stiffness` is the spring constant and `damping` resists
/// relative motion along the spring axis.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Muscle {
    /// First particle index.
    pub a: usize,
    /// Second particle index.
    pub b: usize,
    /// Passive rest length.
    pub rest: f32,
    /// Spring stiffness in inverse seconds squared.
    pub stiffness: f32,
    /// Axial damping in inverse seconds.
    pub damping: f32,
    /// Controller output in `[-1, 1]`; positive contracts.
    pub actuation: f32,
    /// Maximum fractional rest-length change at full actuation.
    pub actuation_scale: f32,
}

impl Muscle {
    /// A muscle with useful gameplay defaults: stiff but not rigid, lightly
    /// damped, and up to one-quarter rest-length travel.
    pub fn new(a: usize, b: usize, rest: f32) -> Muscle {
        Muscle {
            a,
            b,
            rest,
            stiffness: 120.0,
            damping: 8.0,
            actuation: 0.0,
            actuation_scale: 0.25,
        }
    }

    /// Set stiffness, damping and actuation travel fluently.
    pub fn with_response(mut self, stiffness: f32, damping: f32, actuation_scale: f32) -> Muscle {
        self.stiffness = stiffness;
        self.damping = damping;
        self.actuation_scale = actuation_scale;
        self
    }

    /// Endpoints as `(a, b)`.
    pub fn endpoints(&self) -> (usize, usize) {
        (self.a, self.b)
    }

    /// Rest length after clamped actuation. Positive actuation contracts.
    pub fn actuated_rest(&self) -> f32 {
        let actuation = self.actuation.clamp(-1.0, 1.0);
        (self.rest * (1.0 - actuation * self.actuation_scale)).max(0.0)
    }

    /// Current actuation after clamping to `[-1, 1]`.
    pub fn clamped_actuation(&self) -> f32 {
        self.actuation.clamp(-1.0, 1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Particle {
    pos: Vec2,
    vel: Vec2,
    inv_mass: f32,
    pinned: bool,
}

// Keep each particle's hits in shape order. Adding two pre-summed normals
// would change f32 rounding for the second endpoint of a muscle.
#[derive(Default)]
struct ParticleContacts {
    normals: Vec<Vec2>,
    ranges: Vec<std::ops::Range<usize>>,
}

impl ParticleContacts {
    fn muscle_summary(&self, muscle: &Muscle) -> (f32, Vec2) {
        let mut fraction = 0.0;
        let mut sum = Vec2::ZERO;
        let mut touches = 0;
        for index in [muscle.a, muscle.b] {
            let Some(range) = self.ranges.get(index) else {
                continue;
            };
            if !range.is_empty() {
                fraction += 0.5;
                touches += range.len();
                for &normal in &self.normals[range.clone()] {
                    sum += normal;
                }
            }
        }
        let mean = if touches == 0 {
            Vec2::ZERO
        } else {
            sum / touches as f32
        };
        (fraction, mean)
    }
}

/// A mass–spring soft body whose muscles can be driven by a neural network.
///
/// Particles keep explicit velocities and integrate with semi-implicit Euler.
/// Use a fixed timestep for stable resting behavior, exactly as with
/// [`crate::physics::Physics`].
#[derive(Clone, Debug, PartialEq)]
pub struct SoftBody {
    particles: Vec<Particle>,
    muscles: Vec<Muscle>,
}

impl SoftBody {
    /// Unit-mass particles at rest, with no muscles.
    pub fn new(points: &[Vec2]) -> SoftBody {
        SoftBody {
            particles: points
                .iter()
                .map(|&pos| Particle {
                    pos,
                    vel: Vec2::ZERO,
                    inv_mass: 1.0,
                    pinned: false,
                })
                .collect(),
            muscles: Vec::new(),
        }
    }

    /// A rectangular grid with structural and shear muscles.
    pub fn grid(cols: usize, rows: usize, spacing: f32) -> SoftBody {
        let mut points = Vec::with_capacity(cols.saturating_mul(rows));
        for y in 0..rows {
            for x in 0..cols {
                points.push(Vec2::new(x as f32 * spacing, y as f32 * spacing));
            }
        }
        let mut body = SoftBody::new(&points);
        let diagonal = spacing * 2.0_f32.sqrt();
        for y in 0..rows {
            for x in 0..cols {
                let here = y * cols + x;
                if x + 1 < cols {
                    body.add_muscle(here, here + 1, spacing);
                }
                if y + 1 < rows {
                    body.add_muscle(here, here + cols, spacing);
                }
                if x + 1 < cols && y + 1 < rows {
                    body.add_muscle(here, here + cols + 1, diagonal);
                    body.add_muscle(here + 1, here + cols, diagonal);
                }
            }
        }
        body
    }

    /// Number of particles.
    pub fn particle_count(&self) -> usize {
        self.particles.len()
    }

    /// Number of muscles.
    pub fn muscle_count(&self) -> usize {
        self.muscles.len()
    }

    /// True when there are no particles.
    pub fn is_empty(&self) -> bool {
        self.particles.is_empty()
    }

    /// Add a muscle between two distinct in-range particles.
    pub fn add_muscle(&mut self, a: usize, b: usize, rest: f32) -> bool {
        self.add_muscle_config(Muscle::new(a, b, rest))
    }

    /// Add a fully configured muscle. Invalid endpoints and negative rest
    /// lengths return `false` without changing the body.
    pub fn add_muscle_config(&mut self, muscle: Muscle) -> bool {
        if muscle.a == muscle.b
            || muscle.a >= self.particles.len()
            || muscle.b >= self.particles.len()
            || muscle.rest < 0.0
            || !muscle.rest.is_finite()
        {
            return false;
        }
        self.muscles.push(muscle);
        true
    }

    /// Muscles in insertion order.
    pub fn muscles(&self) -> &[Muscle] {
        &self.muscles
    }

    /// Mutable muscle access for gameplay tuning.
    pub fn muscles_mut(&mut self) -> &mut [Muscle] {
        &mut self.muscles
    }

    /// Current particle positions.
    pub fn positions(&self) -> Vec<Vec2> {
        self.particles.iter().map(|p| p.pos).collect()
    }

    /// Current particle velocities.
    pub fn velocities(&self) -> Vec<Vec2> {
        self.particles.iter().map(|p| p.vel).collect()
    }

    /// One particle position.
    pub fn position(&self, index: usize) -> Option<Vec2> {
        self.particles.get(index).map(|p| p.pos)
    }

    /// One particle velocity.
    pub fn velocity(&self, index: usize) -> Option<Vec2> {
        self.particles.get(index).map(|p| p.vel)
    }

    /// Set one particle's inverse mass. Values at or below zero make it
    /// static in practice, though [`SoftBody::pin`] is clearer for anchors.
    pub fn set_inv_mass(&mut self, index: usize, inv_mass: f32) {
        if let Some(particle) = self.particles.get_mut(index) {
            particle.inv_mass = if inv_mass.is_finite() {
                inv_mass.max(0.0)
            } else {
                0.0
            };
        }
    }

    /// One particle's inverse mass.
    pub fn inv_mass(&self, index: usize) -> Option<f32> {
        self.particles.get(index).map(|p| p.inv_mass)
    }

    /// Pin a particle in place.
    pub fn pin(&mut self, index: usize) {
        if let Some(particle) = self.particles.get_mut(index) {
            particle.pinned = true;
            particle.vel = Vec2::ZERO;
        }
    }

    /// Release a pinned particle.
    pub fn unpin(&mut self, index: usize) {
        if let Some(particle) = self.particles.get_mut(index) {
            particle.pinned = false;
        }
    }

    /// Whether a particle is pinned.
    pub fn is_pinned(&self, index: usize) -> bool {
        self.particles.get(index).map_or(false, |p| p.pinned)
    }

    /// Teleport a particle without changing its velocity.
    pub fn set_position(&mut self, index: usize, position: Vec2) {
        if let Some(particle) = self.particles.get_mut(index) {
            particle.pos = position;
        }
    }

    /// Set a particle velocity directly.
    pub fn set_velocity(&mut self, index: usize, velocity: Vec2) {
        if let Some(particle) = self.particles.get_mut(index) {
            particle.vel = velocity;
        }
    }

    /// Centroid, or zero for an empty body.
    pub fn center(&self) -> Vec2 {
        mean_vec(self.particles.iter().map(|p| p.pos))
    }

    /// Mean particle velocity, or zero for an empty body.
    pub fn mean_velocity(&self) -> Vec2 {
        mean_vec(self.particles.iter().map(|p| p.vel))
    }

    /// Passive strain `(len − rest) / rest` for one muscle.
    pub fn strain(&self, muscle: &Muscle) -> f32 {
        if muscle.a >= self.particles.len()
            || muscle.b >= self.particles.len()
            || muscle.rest == 0.0
        {
            return 0.0;
        }
        let len = (self.particles[muscle.b].pos - self.particles[muscle.a].pos).len();
        (len - muscle.rest) / muscle.rest
    }

    /// Fixed-width sensor vector: centroid x/y, mean velocity x/y, then one
    /// strain per muscle in insertion order.
    pub fn sense(&self) -> Vec<f32> {
        let mut out = self.sensor_prefix(4 + self.muscles.len());
        for muscle in &self.muscles {
            out.push(self.strain(muscle));
        }
        out
    }

    /// Contact-aware fixed-width sensor vector: centroid x/y, mean velocity
    /// x/y, contacting-particle fraction, mean contact normal x/y, then one
    /// strain per muscle in insertion order. The width is
    /// `7 + muscle_count`.
    ///
    /// A particle counts as touching a plane when its signed distance is at
    /// most `1e-4` above the plane; deeper penetration also counts. The normal
    /// is the mean of plane normals over all particle-plane touches, or zero
    /// when there is no contact.
    pub fn sense_with_contacts(&self, planes: &[CollisionPlane]) -> Vec<f32> {
        let (contact_fraction, contact_normal) = self.contact_summary(planes);
        self.contact_sensor_vec(contact_fraction, contact_normal)
    }

    /// Contact-aware sensor vector for mixed collision shapes, using the same
    /// `(7 + muscle_count)` layout as [`SoftBody::sense_with_contacts`].
    /// Plane contacts use the plane normal; circle and capsule contacts use the
    /// outward contact normal at the touching particle.
    pub fn sense_with_shapes(&self, shapes: &[CollisionShape]) -> Vec<f32> {
        let (contact_fraction, contact_normal) = self.contact_summary_shapes(shapes, None);
        self.contact_sensor_vec(contact_fraction, contact_normal)
    }

    /// Distributed tactile sensor vector for mixed collision shapes. The first
    /// seven values match [`SoftBody::sense_with_shapes`]; then each muscle in
    /// insertion order contributes four values: passive strain, endpoint
    /// contact fraction (`0.0`, `0.5`, or `1.0`), and mean endpoint contact
    /// normal x/y. The width is `7 + 4 × muscle_count`.
    ///
    /// This local layout lets one policy output distinguish which part of the
    /// body is touching instead of receiving only a body-wide contact summary.
    pub fn sense_with_muscle_contacts(&self, shapes: &[CollisionShape]) -> Vec<f32> {
        if self.muscles.is_empty() {
            return self.sense_with_shapes(shapes);
        }
        let mut contacts = ParticleContacts::default();
        let (contact_fraction, contact_normal) =
            self.contact_summary_shapes(shapes, Some(&mut contacts));
        let mut out = self.sensor_prefix(7 + 4 * self.muscles.len());
        out.extend_from_slice(&[contact_fraction, contact_normal.x, contact_normal.y]);
        if contacts.normals.is_empty() {
            for muscle in &self.muscles {
                out.extend_from_slice(&[self.strain(muscle), 0.0, 0.0, 0.0]);
            }
            return out;
        }
        for muscle in &self.muscles {
            let (local_fraction, local_normal) = contacts.muscle_summary(muscle);
            out.push(self.strain(muscle));
            out.push(local_fraction);
            out.push(local_normal.x);
            out.push(local_normal.y);
        }
        out
    }

    /// Evaluate a policy and write its outputs into muscle actuation. Returns
    /// `false` and changes nothing unless the network has exactly
    /// `(4 + muscle_count) inputs → muscle_count outputs`.
    pub fn actuate(&mut self, network: &NeuralNetwork) -> bool {
        if network.input_width() != 4 + self.muscles.len()
            || network.output_width() != self.muscles.len()
        {
            return false;
        }
        let inputs = self.sense();
        self.actuate_from_inputs(network, &inputs)
    }

    /// Evaluate a contact-aware policy and write its outputs into muscle
    /// actuation. Returns `false` and changes nothing unless the network has
    /// exactly `(7 + muscle_count) inputs → muscle_count outputs`.
    pub fn actuate_with_contacts(
        &mut self,
        network: &NeuralNetwork,
        planes: &[CollisionPlane],
    ) -> bool {
        if network.input_width() != 7 + self.muscles.len()
            || network.output_width() != self.muscles.len()
        {
            return false;
        }
        let inputs = self.sense_with_contacts(planes);
        self.actuate_from_inputs(network, &inputs)
    }

    /// Evaluate a contact-aware policy against mixed collision shapes and
    /// write its outputs into muscle actuation. Returns `false` and changes
    /// nothing unless the network has `(7 + muscle_count) inputs →
    /// muscle_count outputs`.
    pub fn actuate_with_shapes(
        &mut self,
        network: &NeuralNetwork,
        shapes: &[CollisionShape],
    ) -> bool {
        if network.input_width() != 7 + self.muscles.len()
            || network.output_width() != self.muscles.len()
        {
            return false;
        }
        let inputs = self.sense_with_shapes(shapes);
        self.actuate_from_inputs(network, &inputs)
    }

    /// Evaluate a distributed-tactile policy and write its outputs into muscle
    /// actuation. Returns `false` and changes nothing unless the network has
    /// `(7 + 4 × muscle_count) inputs → muscle_count outputs`.
    pub fn actuate_with_muscle_contacts(
        &mut self,
        network: &NeuralNetwork,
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

    /// Actuate and then advance one step. Integration always runs; the
    /// boolean reports whether the policy shape was accepted.
    pub fn step_with_policy(&mut self, network: &NeuralNetwork, dt: f32, gravity: Vec2) -> bool {
        self.step_with_policy_and_colliders(network, dt, gravity, &[])
    }

    /// Actuate and then advance one step against static collision planes.
    /// Integration always runs; the boolean reports whether the policy shape
    /// was accepted.
    pub fn step_with_policy_and_colliders(
        &mut self,
        network: &NeuralNetwork,
        dt: f32,
        gravity: Vec2,
        planes: &[CollisionPlane],
    ) -> bool {
        let accepted = self.actuate(network);
        self.step_with_colliders(dt, gravity, planes);
        accepted
    }

    /// Actuate from a contact-aware policy and advance one step against the
    /// same collision planes. Integration always runs; the boolean reports
    /// whether the `(7 + muscle_count) → muscle_count` shape was accepted.
    pub fn step_with_contact_policy_and_colliders(
        &mut self,
        network: &NeuralNetwork,
        dt: f32,
        gravity: Vec2,
        planes: &[CollisionPlane],
    ) -> bool {
        let accepted = self.actuate_with_contacts(network, planes);
        self.step_with_colliders(dt, gravity, planes);
        accepted
    }

    /// Actuate from a contact-aware policy and advance one step against mixed
    /// collision shapes. Integration always runs; the boolean reports whether
    /// the `(7 + muscle_count) → muscle_count` shape was accepted.
    pub fn step_with_contact_policy_and_shapes(
        &mut self,
        network: &NeuralNetwork,
        dt: f32,
        gravity: Vec2,
        shapes: &[CollisionShape],
    ) -> bool {
        let accepted = self.actuate_with_shapes(network, shapes);
        self.step_with_shapes(dt, gravity, shapes);
        accepted
    }

    /// Actuate from a distributed-tactile policy and advance one step against
    /// mixed collision shapes. Integration always runs; the boolean reports
    /// whether the `(7 + 4 × muscle_count) → muscle_count` shape was accepted.
    pub fn step_with_muscle_contact_policy_and_shapes(
        &mut self,
        network: &NeuralNetwork,
        dt: f32,
        gravity: Vec2,
        shapes: &[CollisionShape],
    ) -> bool {
        let accepted = self.actuate_with_muscle_contacts(network, shapes);
        self.step_with_shapes(dt, gravity, shapes);
        accepted
    }

    /// Actuate from a legacy `(4 + muscle_count)` policy and advance one step
    /// against mixed collision shapes. Integration always runs.
    pub fn step_with_policy_and_shapes(
        &mut self,
        network: &NeuralNetwork,
        dt: f32,
        gravity: Vec2,
        shapes: &[CollisionShape],
    ) -> bool {
        let accepted = self.actuate(network);
        self.step_with_shapes(dt, gravity, shapes);
        accepted
    }

    /// Advance by `dt` seconds under `gravity`. Non-positive or non-finite
    /// `dt` is a no-op so paused games can call this unconditionally.
    pub fn step(&mut self, dt: f32, gravity: Vec2) {
        self.step_with_colliders(dt, gravity, &[]);
    }

    /// Advance by `dt` seconds under `gravity`, then project particles out of
    /// every collision plane in slice order. Non-positive or non-finite `dt`
    /// remains a no-op.
    pub fn step_with_colliders(&mut self, dt: f32, gravity: Vec2, planes: &[CollisionPlane]) {
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
        self.integrate(dt, gravity);
        self.resolve_colliders(planes);
    }

    /// Advance by `dt` seconds under `gravity`, then project particles out of
    /// every mixed collision shape in slice order. Non-positive or non-finite
    /// `dt` remains a no-op.
    pub fn step_with_shapes(&mut self, dt: f32, gravity: Vec2, shapes: &[CollisionShape]) {
        if dt <= 0.0 || !dt.is_finite() {
            return;
        }
        self.integrate(dt, gravity);
        self.resolve_shapes(shapes);
    }

    fn integrate(&mut self, dt: f32, gravity: Vec2) {
        let mut forces = vec![Vec2::ZERO; self.particles.len()];
        for muscle in &self.muscles {
            if muscle.a >= self.particles.len() || muscle.b >= self.particles.len() {
                continue;
            }
            let pa = self.particles[muscle.a];
            let pb = self.particles[muscle.b];
            let delta = pb.pos - pa.pos;
            let len = delta.len();
            if len <= 1e-6 {
                continue;
            }
            let dir = delta / len;
            let extension = len - muscle.actuated_rest();
            let relative_speed = (pb.vel - pa.vel).dot(dir);
            let magnitude = muscle.stiffness * extension + muscle.damping * relative_speed;
            let force = dir * magnitude;
            forces[muscle.a] += force;
            forces[muscle.b] -= force;
        }
        for (i, particle) in self.particles.iter_mut().enumerate() {
            if particle.pinned || particle.inv_mass <= 0.0 {
                particle.vel = Vec2::ZERO;
                continue;
            }
            let acceleration = gravity + forces[i] * particle.inv_mass;
            particle.vel += acceleration * dt;
            particle.pos += particle.vel * dt;
        }
    }

    fn sensor_prefix(&self, width: usize) -> Vec<f32> {
        let center = self.center();
        let velocity = self.mean_velocity();
        let mut out = Vec::with_capacity(width);
        out.extend_from_slice(&[center.x, center.y, velocity.x, velocity.y]);
        out
    }

    fn contact_sensor_vec(&self, contact_fraction: f32, contact_normal: Vec2) -> Vec<f32> {
        let mut out = self.sensor_prefix(7 + self.muscles.len());
        out.extend_from_slice(&[contact_fraction, contact_normal.x, contact_normal.y]);
        for muscle in &self.muscles {
            out.push(self.strain(muscle));
        }
        out
    }

    fn actuate_from_inputs(&mut self, network: &NeuralNetwork, inputs: &[f32]) -> bool {
        let Some(outputs) = network.eval(inputs) else {
            return false;
        };
        if outputs.len() != self.muscles.len() {
            return false;
        }
        for (muscle, &output) in self.muscles.iter_mut().zip(outputs.iter()) {
            muscle.actuation = output.clamp(-1.0, 1.0);
        }
        true
    }

    fn contact_summary(&self, planes: &[CollisionPlane]) -> (f32, Vec2) {
        if self.particles.is_empty() {
            return (0.0, Vec2::ZERO);
        }
        let mut contacting_particles = 0_usize;
        let mut normal_sum = Vec2::ZERO;
        let mut touches = 0_usize;
        for particle in &self.particles {
            let mut particle_touching = false;
            for plane in planes {
                let signed = (particle.pos - plane.point).dot(plane.normal);
                if signed <= CONTACT_TOLERANCE {
                    particle_touching = true;
                    normal_sum += plane.normal;
                    touches += 1;
                }
            }
            if particle_touching {
                contacting_particles += 1;
            }
        }
        let fraction = contacting_particles as f32 / self.particles.len() as f32;
        let normal = if touches == 0 {
            Vec2::ZERO
        } else {
            normal_sum / touches as f32
        };
        (fraction, normal)
    }

    fn contact_summary_shapes(
        &self,
        shapes: &[CollisionShape],
        mut contacts: Option<&mut ParticleContacts>,
    ) -> (f32, Vec2) {
        if self.particles.is_empty() || shapes.is_empty() {
            return (0.0, Vec2::ZERO);
        }
        if let Some(cache) = contacts.as_deref_mut() {
            cache.ranges.reserve(self.particles.len());
        }
        let mut contacting_particles = 0_usize;
        let mut normal_sum = Vec2::ZERO;
        let mut touches = 0_usize;
        for particle in &self.particles {
            let start = touches;
            for shape in shapes {
                if let Some(normal) = contact_normal(*shape, particle.pos) {
                    if let Some(cache) = contacts.as_deref_mut() {
                        cache.normals.push(normal);
                    }
                    normal_sum += normal;
                    touches += 1;
                }
            }
            if let Some(cache) = contacts.as_deref_mut() {
                cache.ranges.push(start..touches);
            }
            if start != touches {
                contacting_particles += 1;
            }
        }
        let fraction = contacting_particles as f32 / self.particles.len() as f32;
        let normal = if touches == 0 {
            Vec2::ZERO
        } else {
            normal_sum / touches as f32
        };
        (fraction, normal)
    }

    fn resolve_colliders(&mut self, planes: &[CollisionPlane]) {
        for plane in planes {
            for i in 0..self.particles.len() {
                let signed = (self.particles[i].pos - plane.point).dot(plane.normal);
                self.resolve_contact(i, signed, || plane.normal, plane.friction);
            }
        }
    }

    fn resolve_shapes(&mut self, shapes: &[CollisionShape]) {
        for &shape in shapes {
            match shape {
                CollisionShape::Plane(plane) => self.resolve_colliders(&[plane]),
                CollisionShape::Circle(circle) => {
                    self.resolve_radial(circle.radius, circle.friction, |pos| pos - circle.center)
                }
                CollisionShape::Capsule(capsule) => {
                    self.resolve_radial(capsule.radius, capsule.friction, |pos| {
                        capsule_delta(capsule, pos)
                    })
                }
            }
        }
    }

    fn resolve_radial(&mut self, radius: f32, friction: f32, delta_at: impl Fn(Vec2) -> Vec2) {
        for i in 0..self.particles.len() {
            let delta = delta_at(self.particles[i].pos);
            self.resolve_contact(i, delta.len() - radius, || radial_normal(delta), friction);
        }
    }

    fn resolve_contact(
        &mut self,
        index: usize,
        signed: f32,
        normal: impl FnOnce() -> Vec2,
        friction: f32,
    ) {
        let particle = &mut self.particles[index];
        if particle.pinned || particle.inv_mass <= 0.0 || signed >= 0.0 {
            return;
        }
        let normal = normal();
        particle.pos -= normal * signed;
        let inward_speed = particle.vel.dot(normal);
        if inward_speed < 0.0 {
            particle.vel -= normal * inward_speed;
        }
        let normal_velocity = normal * particle.vel.dot(normal);
        let tangential_velocity = particle.vel - normal_velocity;
        particle.vel = normal_velocity + tangential_velocity * (1.0 - friction);
    }
}

fn radial_normal(delta: Vec2) -> Vec2 {
    if delta.len_sq() > 1e-12 {
        delta.normalize()
    } else {
        Vec2::X
    }
}

fn capsule_delta(capsule: CollisionCapsule, pos: Vec2) -> Vec2 {
    let segment = capsule.b - capsule.a;
    let len_sq = segment.len_sq();
    let closest = if len_sq <= 1e-12 {
        capsule.a
    } else {
        let t = ((pos - capsule.a).dot(segment) / len_sq).clamp(0.0, 1.0);
        capsule.a + segment * t
    };
    pos - closest
}

fn contact_normal(shape: CollisionShape, pos: Vec2) -> Option<Vec2> {
    let (delta, radius) = match shape {
        CollisionShape::Plane(plane) => {
            let signed = (pos - plane.point).dot(plane.normal);
            return (signed <= CONTACT_TOLERANCE).then_some(plane.normal);
        }
        CollisionShape::Circle(circle) => (pos - circle.center, circle.radius),
        CollisionShape::Capsule(capsule) => (capsule_delta(capsule, pos), capsule.radius),
    };
    (delta.len() - radius <= CONTACT_TOLERANCE).then(|| radial_normal(delta))
}

fn mean_vec(values: impl ExactSizeIterator<Item = Vec2>) -> Vec2 {
    let count = values.len();
    if count == 0 {
        return Vec2::ZERO;
    }
    let mut sum = Vec2::ZERO;
    for v in values {
        sum += v;
    }
    sum / count as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn constant_network(inputs: usize, outputs: usize, bias: f32) -> NeuralNetwork {
        let layer = NeuralLayer::new(
            inputs,
            outputs,
            &vec![0.0; inputs * outputs],
            &vec![bias; outputs],
            Activation::Tanh,
        )
        .expect("shape is valid");
        NeuralNetwork::new(inputs, vec![layer]).expect("chain is valid")
    }

    #[test]
    fn layer_affine_arithmetic_and_accessors() {
        let layer =
            NeuralLayer::new(2, 2, &[2.0, -1.0, -1.0, 3.0], &[0.5, -0.25], Activation::Identity)
                .expect("shape is valid");
        assert_eq!(layer.inputs(), 2);
        assert_eq!(layer.outputs(), 2);
        assert_eq!(layer.weights().len(), 4);
        assert_eq!(layer.biases().len(), 2);
        assert_eq!(layer.activation(), Activation::Identity);
        let out = layer.eval(&[3.0, 2.0]).expect("input width matches");
        assert_eq!(out, vec![4.5, 2.75]);
        assert!(layer.eval(&[1.0]).is_none());
        assert!(NeuralLayer::new(2, 1, &[1.0], &[0.0], Activation::Identity).is_none());
    }

    #[test]
    fn local_policy_matches_dense_arithmetic_including_signed_zero() {
        let mut weights = [0.0; 4 * 12];
        weights[3] = 1.0;
        weights[6] = -0.5;
        weights[12] = 2.0;
        weights[23] = -1.0;
        let biases = [0.25, 0.0, -0.0, 1.0];
        let layer =
            NeuralLayer::new(12, 4, &weights, &biases, Activation::Identity).expect("valid shape");
        assert_eq!(layer.active, [3..7, 0..12, 0..0, 0..0]);
        let mut input = [1.0; 12];
        input[3] = -1.25;
        for first in [1.0, -0.0, f32::INFINITY, f32::NAN] {
            input[0] = first;
            let actual = layer.eval(&input).expect("matching inputs");
            for (o, row) in weights.chunks_exact(12).enumerate() {
                let expected = row
                    .iter()
                    .zip(input)
                    .fold(biases[o], |sum, (w, x)| sum + w * x);
                if expected.is_nan() {
                    assert!(actual[o].is_nan());
                } else {
                    assert_eq!(actual[o].to_bits(), expected.to_bits());
                }
            }
        }
        let bias_only =
            NeuralLayer::new(0, 1, &[], &[-0.0], Activation::Identity).expect("empty row");
        assert_eq!(bias_only.eval(&[]).expect("empty inputs")[0].to_bits(), (-0.0_f32).to_bits());
    }

    #[test]
    fn activations_have_expected_shape() {
        assert_eq!(Activation::Identity.apply(-2.0), -2.0);
        assert_eq!(Activation::Relu.apply(-2.0), 0.0);
        assert_eq!(Activation::Relu.apply(2.0), 2.0);
        assert!(Activation::Tanh.apply(0.0) == 0.0);
        assert!(Activation::Tanh.apply(10.0) > 0.999);
    }

    #[test]
    fn network_chains_layers_and_reports_shape() {
        let hidden = NeuralLayer::new(2, 2, &[1.0, 0.0, 0.0, 1.0], &[0.5, -0.5], Activation::Relu)
            .expect("shape is valid");
        let output = NeuralLayer::new(2, 1, &[0.5, 0.5], &[0.0], Activation::Identity)
            .expect("shape is valid");
        let net = NeuralNetwork::new(2, vec![hidden, output]).expect("chain is valid");
        assert_eq!(net.input_width(), 2);
        assert_eq!(net.output_width(), 1);
        assert_eq!(net.layer_count(), 2);
        assert_eq!(net.layers().len(), 2);
        assert_eq!(net.parameter_count(), 9);
        assert_eq!(net.eval(&[1.0, 1.0]), Some(vec![1.0]));
        assert!(net.eval(&[1.0]).is_none());
    }

    #[test]
    fn muscle_actuation_contracts_and_relaxes() {
        let mut muscle = Muscle::new(0, 1, 40.0).with_response(80.0, 4.0, 0.25);
        assert_eq!(muscle.endpoints(), (0, 1));
        assert_eq!(muscle.actuated_rest(), 40.0);
        muscle.actuation = 1.0;
        assert_eq!(muscle.clamped_actuation(), 1.0);
        assert_eq!(muscle.actuated_rest(), 30.0);
        muscle.actuation = -1.0;
        assert_eq!(muscle.actuated_rest(), 50.0);
        muscle.actuation = 8.0;
        assert_eq!(muscle.actuated_rest(), 30.0);
    }

    #[test]
    fn invalid_body_operations_are_safe() {
        let mut body = SoftBody::new(&[]);
        assert!(body.is_empty());
        assert_eq!(body.center(), Vec2::ZERO);
        assert_eq!(body.mean_velocity(), Vec2::ZERO);
        assert!(!body.add_muscle(0, 0, 1.0));
        assert!(!body.add_muscle_config(Muscle::new(0, 1, 1.0)));
        body.pin(0);
        body.unpin(0);
        assert!(!body.is_pinned(0));
        body.set_position(0, Vec2::ZERO);
        body.set_velocity(0, Vec2::ZERO);
        body.set_inv_mass(0, 1.0);
        assert_eq!(body.inv_mass(0), None);
        body.step(1.0 / 60.0, Vec2::new(0.0, 100.0));
    }

    #[test]
    fn grid_has_structural_and_shear_muscles() {
        let body = SoftBody::grid(3, 2, 10.0);
        assert_eq!(body.particle_count(), 6);
        assert_eq!(body.muscle_count(), 11);
        assert_eq!(body.position(4), Some(Vec2::new(10.0, 10.0)));
    }

    #[test]
    fn spring_pulls_particles_toward_rest() {
        let mut body = SoftBody::new(&[Vec2::new(0.0, 0.0), Vec2::new(80.0, 0.0)]);
        assert!(body.add_muscle(0, 1, 40.0));
        for _ in 0..120 {
            body.step(1.0 / 120.0, Vec2::ZERO);
        }
        let distance = body.position(1).unwrap().x - body.position(0).unwrap().x;
        assert!(distance < 80.0, "distance {distance}");
        assert!(distance > 20.0, "distance {distance}");
    }

    #[test]
    fn positive_policy_output_contracts_target_rest() {
        let mut body = SoftBody::new(&[Vec2::new(0.0, 0.0), Vec2::new(40.0, 0.0)]);
        assert!(body.add_muscle(0, 1, 40.0));
        let policy = constant_network(5, 1, 1.0);
        assert!(body.actuate(&policy));
        let muscle = body.muscles()[0];
        assert!(muscle.actuation > 0.0 && muscle.actuation < 1.0);
        assert!(muscle.actuated_rest() < 40.0);
        assert_eq!(body.sense().len(), 5);
    }

    #[test]
    fn wrong_policy_shape_is_rejected_without_mutation() {
        let mut body = SoftBody::new(&[Vec2::new(0.0, 0.0), Vec2::new(40.0, 0.0)]);
        assert!(body.add_muscle(0, 1, 40.0));
        assert!(!body.actuate(&constant_network(4, 1, 1.0)));
        assert!(!body.actuate(&constant_network(5, 2, 1.0)));
        assert_eq!(body.muscles()[0].actuation, 0.0);
    }

    #[test]
    fn pinned_particles_do_not_move_and_mass_is_configurable() {
        let mut body = SoftBody::new(&[Vec2::ZERO, Vec2::new(10.0, 0.0)]);
        body.pin(0);
        assert!(body.is_pinned(0));
        body.set_velocity(0, Vec2::new(100.0, 0.0));
        body.set_inv_mass(1, 0.5);
        assert_eq!(body.inv_mass(1), Some(0.5));
        body.step(1.0, Vec2::new(0.0, 10.0));
        assert_eq!(body.position(0), Some(Vec2::ZERO));
        body.unpin(0);
        assert!(!body.is_pinned(0));
    }

    #[test]
    fn sensor_means_keep_particle_order() {
        assert_eq!(SoftBody::new(&[]).sense(), [0.0; 4]);
        // Adding the small term before cancellation would lose it.
        let mut body = SoftBody::new(&[
            Vec2::new(1e20, 0.0),
            Vec2::new(-1e20, 0.0),
            Vec2::new(3.0, 0.0),
        ]);
        body.set_velocity(0, Vec2::new(0.0, -1e20));
        body.set_velocity(1, Vec2::new(0.0, 1e20));
        body.set_velocity(2, Vec2::new(0.0, -6.0));
        assert_eq!(body.sense(), [1.0, 0.0, 0.0, -2.0]);
    }

    #[test]
    fn sense_reports_centroid_velocity_and_strain() {
        let mut body = SoftBody::new(&[Vec2::ZERO, Vec2::new(4.0, 0.0)]);
        assert!(body.add_muscle(0, 1, 2.0));
        body.set_position(1, Vec2::new(6.0, 0.0));
        body.set_velocity(0, Vec2::new(1.0, 0.0));
        body.set_velocity(1, Vec2::new(1.0, 0.0));
        let sense = body.sense();
        assert_eq!(sense, vec![3.0, 0.0, 1.0, 0.0, 2.0]);
    }

    #[test]
    fn collision_plane_normalizes_and_clamps_friction() {
        let plane = CollisionPlane::new(Vec2::new(0.0, 4.0), Vec2::new(0.0, -2.0), 7.0)
            .expect("valid plane");
        assert_eq!(plane.point(), Vec2::new(0.0, 4.0));
        assert_eq!(plane.normal(), Vec2::new(0.0, -1.0));
        assert_eq!(plane.friction(), 1.0);
        assert!(CollisionPlane::new(Vec2::ZERO, Vec2::ZERO, 0.0).is_none());
        assert!(CollisionPlane::new(Vec2::ZERO, Vec2::new(0.0, -1.0), f32::NAN).is_none());
        let frictionless = CollisionPlane::new(Vec2::ZERO, Vec2::new(0.0, -1.0), -2.0)
            .expect("negative friction clamps");
        assert_eq!(frictionless.friction(), 0.0);
    }

    #[test]
    fn floor_collision_catches_falling_particle() {
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 4.0), Vec2::new(0.0, -1.0), 0.0).expect("floor");
        let mut body = SoftBody::new(&[Vec2::ZERO]);
        for _ in 0..180 {
            body.step_with_colliders(1.0 / 60.0, Vec2::new(0.0, 120.0), &[floor]);
        }
        let position = body.position(0).expect("particle exists");
        assert!(position.y <= 4.0001, "position {position:?}");
        assert!(position.y > 3.9, "position {position:?}");
    }

    #[test]
    fn contact_removes_inward_velocity_and_applies_friction() {
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 4.0), Vec2::new(0.0, -1.0), 0.5).expect("floor");
        let mut body = SoftBody::new(&[Vec2::new(0.0, 5.0)]);
        body.set_velocity(0, Vec2::new(4.0, 2.0));
        body.step_with_colliders(1e-6, Vec2::ZERO, &[floor]);
        assert_eq!(body.position(0).expect("particle exists").y, 4.0);
        let velocity = body.velocity(0).expect("particle exists");
        assert!(velocity.x < 2.1 && velocity.x > 1.9, "velocity {velocity:?}");
        assert!(velocity.y.abs() < 1e-4, "velocity {velocity:?}");
    }

    #[test]
    fn pinned_particles_ignore_collision_planes() {
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 4.0), Vec2::new(0.0, -1.0), 0.0).expect("floor");
        let mut body = SoftBody::new(&[Vec2::new(0.0, 8.0)]);
        body.pin(0);
        body.step_with_colliders(1.0 / 60.0, Vec2::new(0.0, 120.0), &[floor]);
        assert_eq!(body.position(0), Some(Vec2::new(0.0, 8.0)));
    }

    #[test]
    fn contact_sensing_reports_fraction_and_mean_normal() {
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 4.0), Vec2::new(0.0, -1.0), 0.0).expect("floor");
        let body = SoftBody::new(&[Vec2::new(0.0, 4.0), Vec2::new(2.0, 0.0)]);
        let sense = body.sense_with_contacts(&[floor]);
        assert_eq!(sense.len(), 7);
        assert_eq!(sense[4], 0.5);
        assert_eq!(sense[5], 0.0);
        assert_eq!(sense[6], -1.0);

        let clear = body.sense_with_contacts(&[]);
        assert_eq!(clear[4], 0.0);
        assert_eq!(clear[5], 0.0);
        assert_eq!(clear[6], 0.0);
    }

    #[test]
    fn contact_sensing_uses_fixed_tolerance() {
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 4.0), Vec2::new(0.0, -1.0), 0.0).expect("floor");
        let touching = SoftBody::new(&[Vec2::new(0.0, 4.0 - 1e-4)]);
        assert_eq!(touching.sense_with_contacts(&[floor])[4], 1.0);
        let separated = SoftBody::new(&[Vec2::new(0.0, 4.0 - 2e-4)]);
        assert_eq!(separated.sense_with_contacts(&[floor])[4], 0.0);
    }

    #[test]
    fn contact_sensing_inserts_three_values_before_strains() {
        let mut body = SoftBody::new(&[Vec2::new(0.0, 4.0), Vec2::new(4.0, 4.0)]);
        assert!(body.add_muscle(0, 1, 2.0));
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 4.0), Vec2::new(0.0, -1.0), 0.0).expect("floor");
        let sense = body.sense_with_contacts(&[floor]);
        assert_eq!(sense.len(), 8);
        assert_eq!(sense[4], 1.0);
        assert!(sense[7] > 0.0, "stretched strain {}", sense[7]);
        assert_eq!(body.sense().len(), 5);
    }

    #[test]
    fn contact_policy_actuates_from_contact_fraction() {
        let mut body = SoftBody::new(&[Vec2::new(0.0, 4.0), Vec2::new(4.0, 4.0)]);
        assert!(body.add_muscle(0, 1, 4.0));
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 4.0), Vec2::new(0.0, -1.0), 0.0).expect("floor");
        let inputs = 7 + body.muscle_count();
        let mut weights = vec![0.0; inputs];
        weights[4] = 1.0;
        let layer = NeuralLayer::new(inputs, 1, &weights, &[0.0], Activation::Identity)
            .expect("shape is valid");
        let policy = NeuralNetwork::new(inputs, vec![layer]).expect("chain is valid");
        assert!(body.actuate_with_contacts(&policy, &[floor]));
        assert_eq!(body.muscles()[0].actuation, 1.0);
        assert!(!body.actuate(&policy));
    }

    #[test]
    fn wrong_contact_policy_shape_is_rejected_without_mutation() {
        let mut body = SoftBody::new(&[Vec2::new(0.0, 0.0), Vec2::new(4.0, 0.0)]);
        assert!(body.add_muscle(0, 1, 4.0));
        assert!(!body.actuate_with_contacts(&constant_network(7, 1, 1.0), &[]));
        assert!(!body.actuate_with_contacts(&constant_network(8, 2, 1.0), &[]));
        assert_eq!(body.muscles()[0].actuation, 0.0);
    }

    #[test]
    fn contact_aware_policy_replay_is_same_machine_exact() {
        let build = || SoftBody::grid(3, 3, 10.0);
        let (mut a, mut b) = (build(), build());
        let inputs = 7 + a.muscle_count();
        let outputs = a.muscle_count();
        let policy = constant_network(inputs, outputs, 0.5);
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 28.0), Vec2::new(0.0, -1.0), 0.25).expect("floor");
        for _ in 0..30 {
            assert!(a.step_with_contact_policy_and_colliders(
                &policy,
                1.0 / 120.0,
                Vec2::new(0.0, 100.0),
                &[floor]
            ));
            assert!(b.step_with_contact_policy_and_colliders(
                &policy,
                1.0 / 120.0,
                Vec2::new(0.0, 100.0),
                &[floor]
            ));
        }
        assert_eq!(a, b);
    }

    #[test]
    fn collision_circle_validates_radius_and_clamps_friction() {
        let circle = CollisionCircle::new(Vec2::new(5.0, 5.0), 3.0, 8.0).expect("circle");
        assert_eq!(circle.center(), Vec2::new(5.0, 5.0));
        assert_eq!(circle.radius(), 3.0);
        assert_eq!(circle.friction(), 1.0);
        assert!(CollisionCircle::new(Vec2::ZERO, 0.0, 0.0).is_none());
        assert!(CollisionCircle::new(Vec2::ZERO, -1.0, 0.0).is_none());
        assert!(CollisionCircle::new(Vec2::ZERO, f32::NAN, 0.0).is_none());
        let frictionless = CollisionCircle::new(Vec2::ZERO, 1.0, -2.0).expect("clamps");
        assert_eq!(frictionless.friction(), 0.0);
    }

    #[test]
    fn radial_sensors_include_near_misses_without_resolving_them() {
        let circle = CollisionCircle::new(Vec2::ZERO, 1.0, 0.5).expect("circle");
        let rail = CollisionCapsule::new(-Vec2::X, Vec2::X, 1.0, 0.5).expect("rail");
        let points = [
            Vec2::Y,
            Vec2::new(0.0, 1.0 + CONTACT_TOLERANCE * 0.5),
            Vec2::new(0.0, 1.0 + CONTACT_TOLERANCE * 2.0),
        ];
        for shape in [CollisionShape::from(circle), CollisionShape::from(rail)] {
            let mut body = SoftBody::new(&points);
            body.set_velocity(1, Vec2::new(2.0, -1.0));
            let sense = body.sense_with_shapes(&[shape]);
            assert_eq!(&sense[4..7], &[2.0 / 3.0, 0.0, 1.0]);
            assert_eq!(contact_normal(shape, Vec2::new(f32::NAN, 0.0)), None);
            let before = body.clone();
            body.resolve_shapes(&[shape]);
            assert_eq!(body, before);
        }
    }

    #[test]
    fn mixed_radial_shapes_use_the_previous_correction_in_slice_order() {
        let circle = CollisionCircle::new(Vec2::ZERO, 1.0, 0.0).expect("circle");
        let rail = CollisionCapsule::new(Vec2::new(1.25, -1.0), Vec2::new(1.25, 1.0), 1.0, 0.0)
            .expect("rail");
        let mut a = SoftBody::new(&[Vec2::new(0.5, 0.0)]);
        let mut b = a.clone();
        a.step_with_shapes(0.01, Vec2::ZERO, &[circle.into(), rail.into()]);
        b.step_with_shapes(0.01, Vec2::ZERO, &[rail.into(), circle.into()]);
        assert_eq!(a.position(0), Some(Vec2::new(0.25, 0.0)));
        assert_eq!(b.position(0), Some(Vec2::X));
    }

    #[test]
    fn circle_collision_projects_radially_outward() {
        let circle = CollisionCircle::new(Vec2::new(5.0, 5.0), 3.0, 0.0).expect("circle");
        let mut body = SoftBody::new(&[Vec2::new(7.0, 5.0)]);
        body.step_with_shapes(1.0 / 120.0, Vec2::ZERO, &[CollisionShape::from(circle)]);
        assert_eq!(body.position(0), Some(Vec2::new(8.0, 5.0)));
        assert_eq!(body.velocity(0), Some(Vec2::ZERO));
    }

    #[test]
    fn circle_center_fallback_projects_positive_x() {
        let circle = CollisionCircle::new(Vec2::new(5.0, 5.0), 3.0, 0.0).expect("circle");
        let mut body = SoftBody::new(&[Vec2::new(5.0, 5.0)]);
        body.step_with_shapes(1.0 / 120.0, Vec2::ZERO, &[CollisionShape::from(circle)]);
        assert_eq!(body.position(0), Some(Vec2::new(8.0, 5.0)));
    }

    #[test]
    fn circle_collision_applies_tangential_friction() {
        let circle = CollisionCircle::new(Vec2::new(100.0, 100.0), 20.0, 0.5).expect("circle");
        let mut body = SoftBody::new(&[Vec2::new(100.0, 84.0)]);
        body.set_velocity(0, Vec2::new(30.0, 0.0));
        body.step_with_shapes(1e-12, Vec2::ZERO, &[CollisionShape::from(circle)]);
        let pos = body.position(0).expect("particle exists");
        assert!((pos - Vec2::new(100.0, 100.0)).len() >= 20.0 - 1e-3);
        let velocity = body.velocity(0).expect("particle exists");
        assert!((velocity.x - 15.0).abs() < 1e-3, "vx {}", velocity.x);
        assert_eq!(velocity.y, 0.0);
    }

    #[test]
    fn circle_contact_sensing_uses_radial_normal() {
        let circle = CollisionCircle::new(Vec2::new(5.0, 5.0), 2.0, 0.0).expect("circle");
        let body = SoftBody::new(&[Vec2::new(7.0, 5.0), Vec2::new(20.0, 20.0)]);
        let shapes = [CollisionShape::from(circle)];
        let sense = body.sense_with_shapes(&shapes);
        assert_eq!(sense.len(), 7);
        assert_eq!(sense[4], 0.5);
        assert_eq!(sense[5], 1.0);
        assert_eq!(sense[6], 0.0);
    }

    #[test]
    fn collision_capsule_validates_radius_and_clamps_friction() {
        let capsule = CollisionCapsule::new(Vec2::new(1.0, 2.0), Vec2::new(5.0, 2.0), 2.0, 8.0)
            .expect("capsule");
        assert_eq!(capsule.a(), Vec2::new(1.0, 2.0));
        assert_eq!(capsule.b(), Vec2::new(5.0, 2.0));
        assert_eq!(capsule.radius(), 2.0);
        assert_eq!(capsule.friction(), 1.0);
        assert!(CollisionCapsule::new(Vec2::ZERO, Vec2::X, 0.0, 0.0).is_none());
        assert!(CollisionCapsule::new(Vec2::ZERO, Vec2::X, -1.0, 0.0).is_none());
        assert!(CollisionCapsule::new(Vec2::ZERO, Vec2::X, f32::NAN, 0.0).is_none());
        assert!(CollisionCapsule::new(Vec2::new(f32::NAN, 0.0), Vec2::X, 1.0, 0.0).is_none());
        let frictionless = CollisionCapsule::new(Vec2::ZERO, Vec2::X, 1.0, -2.0).expect("clamps");
        assert_eq!(frictionless.friction(), 0.0);
    }

    #[test]
    fn capsule_collision_projects_perpendicular_from_segment() {
        let capsule = CollisionCapsule::new(Vec2::new(2.0, 5.0), Vec2::new(8.0, 5.0), 2.0, 0.0)
            .expect("capsule");
        let mut body = SoftBody::new(&[Vec2::new(5.0, 4.0)]);
        body.step_with_shapes(1.0 / 120.0, Vec2::ZERO, &[CollisionShape::from(capsule)]);
        assert_eq!(body.position(0), Some(Vec2::new(5.0, 3.0)));
        assert_eq!(body.velocity(0), Some(Vec2::ZERO));
    }

    #[test]
    fn capsule_collision_clamps_closest_point_to_endcap() {
        let capsule = CollisionCapsule::new(Vec2::new(2.0, 5.0), Vec2::new(8.0, 5.0), 2.0, 0.0)
            .expect("capsule");
        let mut body = SoftBody::new(&[Vec2::new(9.0, 5.0)]);
        body.step_with_shapes(1.0 / 120.0, Vec2::ZERO, &[CollisionShape::from(capsule)]);
        assert_eq!(body.position(0), Some(Vec2::new(10.0, 5.0)));
    }

    #[test]
    fn capsule_centerline_fallback_projects_positive_x() {
        let capsule = CollisionCapsule::new(Vec2::new(2.0, 5.0), Vec2::new(8.0, 5.0), 2.0, 0.0)
            .expect("capsule");
        let mut body = SoftBody::new(&[Vec2::new(5.0, 5.0)]);
        body.step_with_shapes(1.0 / 120.0, Vec2::ZERO, &[CollisionShape::from(capsule)]);
        assert_eq!(body.position(0), Some(Vec2::new(7.0, 5.0)));
    }

    #[test]
    fn coincident_capsule_endpoints_behave_like_a_disk() {
        let capsule = CollisionCapsule::new(Vec2::new(5.0, 5.0), Vec2::new(5.0, 5.0), 2.0, 0.0)
            .expect("capsule");
        let mut body = SoftBody::new(&[Vec2::new(6.0, 5.0)]);
        body.step_with_shapes(1.0 / 120.0, Vec2::ZERO, &[CollisionShape::from(capsule)]);
        assert_eq!(body.position(0), Some(Vec2::new(7.0, 5.0)));
    }

    #[test]
    fn capsule_collision_applies_tangential_friction() {
        let capsule = CollisionCapsule::new(Vec2::new(2.0, 5.0), Vec2::new(8.0, 5.0), 2.0, 0.5)
            .expect("capsule");
        let mut body = SoftBody::new(&[Vec2::new(5.0, 4.0)]);
        body.set_velocity(0, Vec2::new(4.0, 2.0));
        body.step_with_shapes(1e-6, Vec2::ZERO, &[CollisionShape::from(capsule)]);
        assert_eq!(body.position(0).expect("particle exists").y, 3.0);
        let velocity = body.velocity(0).expect("particle exists");
        assert!((velocity.x - 2.0).abs() < 1e-4, "vx {}", velocity.x);
        assert!(velocity.y.abs() < 1e-4, "vy {}", velocity.y);
    }

    #[test]
    fn capsule_contact_sensing_uses_segment_outward_normal() {
        let capsule = CollisionCapsule::new(Vec2::new(2.0, 5.0), Vec2::new(8.0, 5.0), 2.0, 0.0)
            .expect("capsule");
        let body = SoftBody::new(&[Vec2::new(5.0, 4.0), Vec2::new(20.0, 20.0)]);
        let shapes = [CollisionShape::from(capsule)];
        let sense = body.sense_with_shapes(&shapes);
        assert_eq!(sense.len(), 7);
        assert_eq!(sense[4], 0.5);
        assert_eq!(sense[5], 0.0);
        assert_eq!(sense[6], -1.0);
    }

    #[test]
    fn capsule_muscle_contact_sensing_uses_endpoint_normal() {
        let capsule = CollisionCapsule::new(Vec2::new(2.0, 5.0), Vec2::new(8.0, 5.0), 2.0, 0.0)
            .expect("capsule");
        let mut body = SoftBody::new(&[Vec2::new(5.0, 4.0), Vec2::new(20.0, 20.0)]);
        assert!(body.add_muscle(0, 1, 15.0));
        let shapes = [CollisionShape::from(capsule)];
        let sense = body.sense_with_muscle_contacts(&shapes);
        assert_eq!(sense[8], 0.5);
        assert_eq!(sense[9], 0.0);
        assert_eq!(sense[10], -1.0);
    }

    #[test]
    fn pinned_particles_ignore_collision_capsules() {
        let capsule =
            CollisionCapsule::new(Vec2::ZERO, Vec2::new(4.0, 0.0), 1.0, 0.0).expect("capsule");
        let mut body = SoftBody::new(&[Vec2::ZERO]);
        body.pin(0);
        body.step_with_shapes(1.0 / 120.0, Vec2::ZERO, &[CollisionShape::from(capsule)]);
        assert_eq!(body.position(0), Some(Vec2::ZERO));
    }

    #[test]
    fn plane_wrapped_as_shape_matches_plane_step_exactly() {
        let build = || SoftBody::grid(3, 2, 10.0);
        let (mut planes_only, mut mixed) = (build(), build());
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 28.0), Vec2::new(0.0, -1.0), 0.25).expect("floor");
        let shapes = [CollisionShape::from(floor)];
        for _ in 0..16 {
            planes_only.step_with_colliders(1.0 / 120.0, Vec2::new(0.0, 100.0), &[floor]);
            mixed.step_with_shapes(1.0 / 120.0, Vec2::new(0.0, 100.0), &shapes);
        }
        assert_eq!(planes_only, mixed);
    }

    #[test]
    fn pinned_particles_ignore_collision_circles() {
        let circle = CollisionCircle::new(Vec2::ZERO, 4.0, 0.0).expect("circle");
        let mut body = SoftBody::new(&[Vec2::ZERO]);
        body.pin(0);
        body.step_with_shapes(1.0 / 120.0, Vec2::ZERO, &[CollisionShape::from(circle)]);
        assert_eq!(body.position(0), Some(Vec2::ZERO));
    }

    #[test]
    fn mixed_shape_contact_policy_replay_is_same_machine_exact() {
        let build = || SoftBody::grid(3, 3, 10.0);
        let (mut a, mut b) = (build(), build());
        let inputs = 7 + a.muscle_count();
        let outputs = a.muscle_count();
        let policy = constant_network(inputs, outputs, 0.5);
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 36.0), Vec2::new(0.0, -1.0), 0.25).expect("floor");
        let post = CollisionCircle::new(Vec2::new(10.0, 24.0), 5.0, 0.5).expect("circle");
        let rail =
            CollisionCapsule::new(Vec2::new(5.0, 30.0), Vec2::new(20.0, 30.0), 2.0, 1.0 / 3.0)
                .expect("capsule");
        let shapes = [
            CollisionShape::from(floor),
            CollisionShape::from(post),
            CollisionShape::from(rail),
        ];
        for _ in 0..30 {
            assert!(a.step_with_contact_policy_and_shapes(
                &policy,
                1.0 / 120.0,
                Vec2::new(0.0, 100.0),
                &shapes
            ));
            assert!(b.step_with_contact_policy_and_shapes(
                &policy,
                1.0 / 120.0,
                Vec2::new(0.0, 100.0),
                &shapes
            ));
        }
        assert_eq!(a, b);
    }

    #[test]
    fn legacy_policy_can_step_against_mixed_shapes() {
        let mut body = SoftBody::new(&[Vec2::ZERO, Vec2::new(4.0, 0.0)]);
        assert!(body.add_muscle(0, 1, 4.0));
        let inputs = 4 + body.muscle_count();
        let policy = constant_network(inputs, body.muscle_count(), 0.5);
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 8.0), Vec2::new(0.0, -1.0), 0.0).expect("floor");
        let post = CollisionCircle::new(Vec2::new(2.0, 4.0), 1.0, 0.0).expect("circle");
        let shapes = [CollisionShape::from(floor), CollisionShape::from(post)];
        assert!(body.step_with_policy_and_shapes(
            &policy,
            1.0 / 120.0,
            Vec2::new(0.0, 10.0),
            &shapes
        ));
        assert!(body.muscles()[0].actuation > 0.0);
    }

    #[test]
    fn muscle_contact_sensing_reports_endpoint_fraction_and_normal() {
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 4.0), Vec2::new(0.0, -1.0), 0.0).expect("floor");
        let mut body = SoftBody::new(&[Vec2::new(0.0, 4.0), Vec2::new(4.0, 0.0)]);
        assert!(body.add_muscle(0, 1, 4.0));
        let shapes = [CollisionShape::from(floor)];
        let sense = body.sense_with_muscle_contacts(&shapes);
        assert_eq!(sense.len(), 11);
        assert_eq!(sense[4], 0.5);
        assert_eq!(sense[8], 0.5);
        assert_eq!(sense[9], 0.0);
        assert_eq!(sense[10], -1.0);
    }

    #[test]
    fn muscle_contact_sensing_uses_shape_radial_normal() {
        let circle = CollisionCircle::new(Vec2::new(5.0, 5.0), 2.0, 0.0).expect("circle");
        let mut body = SoftBody::new(&[Vec2::new(7.0, 5.0), Vec2::new(20.0, 20.0)]);
        assert!(body.add_muscle(0, 1, 13.0));
        let shapes = [CollisionShape::from(circle)];
        let sense = body.sense_with_muscle_contacts(&shapes);
        assert_eq!(sense[8], 0.5);
        assert_eq!(sense[9], 1.0);
        assert_eq!(sense[10], 0.0);
    }

    #[test]
    fn airborne_muscles_keep_strain_and_clear_local_contacts() {
        let mut body = SoftBody::new(&[Vec2::ZERO, Vec2::new(2.0, 0.0)]);
        assert!(body.add_muscle(0, 1, 1.0));
        let post = CollisionCircle::new(Vec2::X, 1.0, 0.0).expect("circle");
        let shapes = [CollisionShape::from(post)];
        // Opposite normals cancel, but both endpoints still touch.
        assert_eq!(&body.sense_with_muscle_contacts(&shapes)[7..], &[1.0, 1.0, 0.0, 0.0]);
        body.set_position(0, Vec2::Y);
        body.set_position(1, Vec2::new(2.0, 1.0));
        let airborne = body.sense_with_muscle_contacts(&shapes);
        assert_eq!(airborne, body.sense_with_muscle_contacts(&[]));
        assert_eq!(&airborne[7..], &[1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn shared_endpoint_contacts_match_separate_particle_pairs() {
        let v = |x: i32, y: i32| Vec2::new(x as f32, y as f32);
        let points = [v(0, 0), v(2, 0), v(8, -5), v(0, 3)];
        let mut body = SoftBody::new(&points);
        let floor = CollisionPlane::new(v(0, 0), v(0, -1), 0.0).expect("floor");
        // Reversing the first pair changes the last bit of the mean y normal.
        let post = CollisionCircle::new(v(1, 2), 3.0, 0.0).expect("post");
        let rail = CollisionCapsule::new(v(0, -1), v(0, -3), 1.0, 0.0).expect("rail");
        let shapes: [CollisionShape; 3] = [floor.into(), post.into(), rail.into()];
        assert_eq!(body.sense_with_muscle_contacts(&shapes), body.sense_with_shapes(&shapes));
        for (a, b) in [(0, 1), (1, 0), (2, 0), (1, 2)] {
            assert!(body.add_muscle(a, b, 1.0));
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
            let bits = |values: Vec<f32>| values.into_iter().map(f32::to_bits).collect::<Vec<_>>();
            assert_eq!(bits(actual), bits(expected));
        }

        body.muscles_mut()[0].b = usize::MAX;
        let actual = body.sense_with_muscle_contacts(&shapes);
        let one = SoftBody::new(&points[..1]).sense_with_shapes(&shapes);
        assert_eq!(actual[8], 0.5);
        assert_eq!(&actual[9..11], &one[5..7]);
    }

    #[test]
    fn muscle_contact_policy_actuates_from_the_touching_muscle() {
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 4.0), Vec2::new(0.0, -1.0), 0.0).expect("floor");
        let mut body = SoftBody::new(&[
            Vec2::new(0.0, 4.0),
            Vec2::new(4.0, 4.0),
            Vec2::new(8.0, 0.0),
            Vec2::new(12.0, 0.0),
        ]);
        assert!(body.add_muscle(0, 1, 4.0));
        assert!(body.add_muscle(2, 3, 4.0));
        let inputs = 7 + 4 * body.muscle_count();
        let outputs = body.muscle_count();
        let mut weights = vec![0.0; inputs * outputs];
        weights[8] = 1.0;
        weights[inputs + 12] = 1.0;
        let layer =
            NeuralLayer::new(inputs, outputs, &weights, &vec![0.0; outputs], Activation::Identity)
                .expect("shape is valid");
        let policy = NeuralNetwork::new(inputs, vec![layer]).expect("chain is valid");
        let shapes = [CollisionShape::from(floor)];
        assert!(body.actuate_with_muscle_contacts(&policy, &shapes));
        assert_eq!(body.muscles()[0].actuation, 1.0);
        assert_eq!(body.muscles()[1].actuation, 0.0);
    }

    #[test]
    fn wrong_muscle_contact_policy_shape_is_rejected_without_mutation() {
        let mut body = SoftBody::new(&[Vec2::ZERO, Vec2::new(4.0, 0.0)]);
        assert!(body.add_muscle(0, 1, 4.0));
        assert!(!body.actuate_with_muscle_contacts(&constant_network(10, 1, 1.0), &[]));
        assert!(!body.actuate_with_muscle_contacts(&constant_network(11, 2, 1.0), &[]));
        assert_eq!(body.muscles()[0].actuation, 0.0);
    }

    #[test]
    fn muscle_contact_policy_replay_is_same_machine_exact() {
        let build = || SoftBody::grid(3, 3, 10.0);
        let (mut a, mut b) = (build(), build());
        let inputs = 7 + 4 * a.muscle_count();
        let outputs = a.muscle_count();
        let policy = constant_network(inputs, outputs, 0.5);
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 36.0), Vec2::new(0.0, -1.0), 0.25).expect("floor");
        let post = CollisionCircle::new(Vec2::new(10.0, 24.0), 5.0, 0.5).expect("circle");
        let rail =
            CollisionCapsule::new(Vec2::new(5.0, 30.0), Vec2::new(20.0, 30.0), 2.0, 1.0 / 3.0)
                .expect("capsule");
        let shapes = [
            CollisionShape::from(floor),
            CollisionShape::from(post),
            CollisionShape::from(rail),
        ];
        for _ in 0..30 {
            assert!(a.step_with_muscle_contact_policy_and_shapes(
                &policy,
                1.0 / 120.0,
                Vec2::new(0.0, 100.0),
                &shapes
            ));
            assert!(b.step_with_muscle_contact_policy_and_shapes(
                &policy,
                1.0 / 120.0,
                Vec2::new(0.0, 100.0),
                &shapes
            ));
        }
        assert_eq!(a, b);
    }

    #[test]
    fn wrong_shape_policy_shape_is_rejected_without_mutation() {
        let mut body = SoftBody::new(&[Vec2::ZERO, Vec2::new(4.0, 0.0)]);
        assert!(body.add_muscle(0, 1, 4.0));
        assert!(!body.actuate_with_shapes(&constant_network(7, 1, 1.0), &[]));
        assert!(!body.actuate_with_shapes(&constant_network(8, 2, 1.0), &[]));
        assert_eq!(body.muscles()[0].actuation, 0.0);
    }

    #[test]
    fn empty_collision_list_matches_legacy_step_exactly() {
        let build = || SoftBody::grid(3, 2, 10.0);
        let (mut legacy, mut explicit) = (build(), build());
        for _ in 0..30 {
            legacy.step(1.0 / 120.0, Vec2::new(0.0, 100.0));
            explicit.step_with_colliders(1.0 / 120.0, Vec2::new(0.0, 100.0), &[]);
        }
        assert_eq!(legacy, explicit);
    }

    #[test]
    fn colliding_policy_replay_is_same_machine_exact() {
        let build = || {
            let mut body = SoftBody::grid(3, 3, 10.0);
            body.pin(0);
            body
        };
        let (mut a, mut b) = (build(), build());
        let inputs = 4 + a.muscle_count();
        let outputs = a.muscle_count();
        let policy = constant_network(inputs, outputs, 0.5);
        let floor =
            CollisionPlane::new(Vec2::new(0.0, 28.0), Vec2::new(0.0, -1.0), 0.25).expect("floor");
        for _ in 0..30 {
            assert!(a.step_with_policy_and_colliders(
                &policy,
                1.0 / 120.0,
                Vec2::new(0.0, 100.0),
                &[floor]
            ));
            assert!(b.step_with_policy_and_colliders(
                &policy,
                1.0 / 120.0,
                Vec2::new(0.0, 100.0),
                &[floor]
            ));
        }
        assert_eq!(a, b);
    }

    #[test]
    fn zero_dt_is_a_noop_and_replay_is_same_machine_exact() {
        let build = || {
            let mut body = SoftBody::grid(3, 3, 10.0);
            body.pin(0);
            body
        };
        let (mut a, mut b) = (build(), build());
        let before = a.clone();
        a.step(0.0, Vec2::new(0.0, 100.0));
        assert_eq!(a, before);
        let inputs = 4 + a.muscle_count();
        let outputs = a.muscle_count();
        let policy = constant_network(inputs, outputs, 0.5);
        for _ in 0..30 {
            assert!(a.step_with_policy(&policy, 1.0 / 120.0, Vec2::new(0.0, 100.0)));
            assert!(b.step_with_policy(&policy, 1.0 / 120.0, Vec2::new(0.0, 100.0)));
        }
        assert_eq!(a, b);
    }
}
