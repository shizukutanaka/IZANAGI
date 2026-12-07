//! Neural surrogate soft-body demo: a closed-loop muscle lattice driven by fixed-point
//! neural inference, colliding deterministically with a static floor, a
//! rounded post and a finite capsule rail.
//!
//! The policy is deliberately tiny and inspectable rather than a black-box
//! checkpoint: each muscle's strain sensor feeds its actuator through one
//! tanh neuron, with an additional endpoint contact-normal input that makes
//! the lattice contract after one of its endpoints touches the floor, post
//! or capsule rail. A stretched muscle contracts; a compressed muscle
//! relaxes. Two independent runs are then compared
//! bit-for-bit and the final state hash is printed.

use izanagi_kit::fixed::Fixed;
use izanagi_kit::neural::{Activation, Layer, Network};
use izanagi_kit::softbody::{
    CollisionCapsule, CollisionCircle, CollisionPlane, CollisionShape, SoftBody,
};
use izanagi_kit::vec::Vec2;
use izanagi_kit::world_hash::hash_state;

fn strain_feedback_policy(muscles: usize) -> Network {
    let inputs = 7 + 4 * muscles;
    let mut weights = vec![Fixed::ZERO; inputs * muscles];
    for muscle in 0..muscles {
        let base = 7 + 4 * muscle;
        // Endpoint contact normal y is base + 3; upward contact normals add a
        // positive contraction bias through this negative weight.
        weights[muscle * inputs + base + 3] = Fixed::from_ratio(-1, 2);
        weights[muscle * inputs + base] = Fixed::ONE;
    }
    let layer = Layer::new(
        inputs,
        muscles,
        &weights,
        &vec![Fixed::ZERO; muscles],
        Activation::Tanh,
    )
    .expect("demo policy shape is valid");
    Network::new(inputs, vec![layer]).expect("demo network shape is valid")
}

fn run() -> (u64, SoftBody) {
    let mut body = SoftBody::grid(5, 4, Fixed::from_int(2));
    let policy = strain_feedback_policy(body.muscle_count());
    let gravity = Vec2::new(Fixed::ZERO, Fixed::from_ratio(1, 16));
    let floor = CollisionPlane::new(
        Vec2::new(Fixed::ZERO, Fixed::from_int(10)),
        Vec2::new(Fixed::ZERO, Fixed::from_int(-1)),
        Fixed::from_ratio(1, 5),
    )
    .expect("floor plane is valid");
    let post = CollisionCircle::new(
        Vec2::new(Fixed::from_int(4), Fixed::from_int(8)),
        Fixed::ONE,
        Fixed::from_ratio(1, 2),
    )
    .expect("post circle is valid");
    let rail = CollisionCapsule::new(
        Vec2::new(Fixed::ONE, Fixed::from_int(7)),
        Vec2::new(Fixed::from_int(7), Fixed::from_int(7)),
        Fixed::from_ratio(1, 2),
        Fixed::from_ratio(1, 3),
    )
    .expect("capsule rail is valid");
    let shapes = [
        CollisionShape::from(floor),
        CollisionShape::from(post),
        CollisionShape::from(rail),
    ];
    for _ in 0..120 {
        assert!(body.step_with_muscle_contact_policy_and_shapes(
            &policy,
            gravity,
            Fixed::from_ratio(9, 10),
            4,
            &shapes
        ));
    }
    (hash_state(&body), body)
}

fn main() {
    let (hash_a, body_a) = run();
    let (hash_b, body_b) = run();
    assert_eq!(hash_a, hash_b, "neural surrogate soft-body replay diverged");
    assert_eq!(body_a, body_b);
    assert_ne!(
        body_a.positions(),
        SoftBody::grid(5, 4, Fixed::from_int(2)).positions()
    );
    let floor = CollisionPlane::new(
        Vec2::new(Fixed::ZERO, Fixed::from_int(10)),
        Vec2::new(Fixed::ZERO, Fixed::from_int(-1)),
        Fixed::from_ratio(1, 5),
    )
    .expect("floor plane is valid");
    let post = CollisionCircle::new(
        Vec2::new(Fixed::from_int(4), Fixed::from_int(8)),
        Fixed::ONE,
        Fixed::from_ratio(1, 2),
    )
    .expect("post circle is valid");
    let rail = CollisionCapsule::new(
        Vec2::new(Fixed::ONE, Fixed::from_int(7)),
        Vec2::new(Fixed::from_int(7), Fixed::from_int(7)),
        Fixed::from_ratio(1, 2),
        Fixed::from_ratio(1, 3),
    )
    .expect("capsule rail is valid");
    assert!(body_a
        .positions()
        .iter()
        .all(|&p| { (p - floor.point()).dot(floor.normal()) >= Fixed::ZERO }));
    assert!(body_a
        .positions()
        .iter()
        .all(|&p| { (p - post.center()).len() >= post.radius() - Fixed::from_raw(4) }));
    assert!(body_a.positions().iter().all(|&p| {
        let clamped_x = p.x.clamp(rail.a().x, rail.b().x);
        let closest = Vec2::new(clamped_x, rail.a().y);
        (p - closest).len() >= rail.radius() - Fixed::from_raw(4)
    }));
    let center = body_a.center();
    assert!(center.y > Fixed::ZERO, "gravity did not deform the lattice");
    assert!(
        center.y <= Fixed::from_int(10),
        "lattice fell through the floor"
    );
    println!(
        "neural surrogate soft-body ok: particles={} muscles={} hash={hash_a:016x} center_raw=({}, {})",
        body_a.particle_count(),
        body_a.muscle_count(),
        center.x.raw(),
        center.y.raw()
    );
}
