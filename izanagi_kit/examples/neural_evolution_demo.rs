//! Deterministic neural surrogate soft-body evolution demo.
//!
//! A triangular crawler starts with a zero contact-aware policy. Seeded
//! `(1 + λ)` generations mutate the fixed-point network, evaluate each mutant
//! in a closed-loop floor simulation, and keep a mutant only when its leftward
//! displacement strictly improves. The triangle can lift and redistribute its
//! contact points, unlike a straight horizontal chain. Running the whole
//! search twice verifies that mutation, selection and the soft-body rollout
//! are all bit-identical.

use izanagi_kit::fixed::Fixed;
use izanagi_kit::neural::{evolve_generation, Activation, Layer, Network};
use izanagi_kit::rng::SplitMix64;
use izanagi_kit::softbody::{CollisionPlane, SoftBody};
use izanagi_kit::vec::Vec2;
use izanagi_kit::world_hash::hash_state;

fn crawler() -> SoftBody {
    let mut body = SoftBody::new(&[
        Vec2::new(Fixed::ZERO, Fixed::ZERO),
        Vec2::new(Fixed::from_int(2), Fixed::ZERO),
        Vec2::new(Fixed::ONE, Fixed::from_int(-2)),
    ]);
    assert!(body.add_muscle(0, 1, Fixed::from_int(2)));
    let side = Vec2::new(Fixed::ONE, Fixed::from_int(-2)).len();
    assert!(body.add_muscle(0, 2, side));
    assert!(body.add_muscle(1, 2, side));
    body
}

fn floor() -> CollisionPlane {
    CollisionPlane::new(
        Vec2::new(Fixed::ZERO, Fixed::from_int(5)),
        Vec2::new(Fixed::ZERO, Fixed::from_int(-1)),
        Fixed::from_ratio(1, 10),
    )
    .expect("floor plane is valid")
}

fn zero_policy(muscles: usize) -> Network {
    let inputs = 7 + muscles;
    let layer = Layer::new(
        inputs,
        muscles,
        &vec![Fixed::ZERO; inputs * muscles],
        &vec![Fixed::ZERO; muscles],
        Activation::Tanh,
    )
    .expect("zero policy shape is valid");
    Network::new(inputs, vec![layer]).expect("zero network shape is valid")
}

fn rollout(policy: &Network) -> SoftBody {
    let mut body = crawler();
    let planes = [floor()];
    let gravity = Vec2::new(Fixed::ZERO, Fixed::from_ratio(1, 16));
    for _ in 0..120 {
        assert!(body.step_with_contact_policy_and_colliders(
            policy,
            gravity,
            Fixed::from_ratio(9, 10),
            4,
            &planes
        ));
    }
    body
}

fn locomotion_fitness(policy: &Network) -> Fixed {
    // Positive values are net leftward displacement from the initial centroid.
    // The direction is arbitrary; the important property is that passive
    // physics has near-zero displacement while coordinated actuation can move.
    crawler().center().x - rollout(policy).center().x
}

fn evolve(seed: u64) -> (Network, Fixed, Fixed, usize) {
    let mut rng = SplitMix64::new(seed);
    let mut champion = zero_policy(crawler().muscle_count());
    let initial_fitness = locomotion_fitness(&champion);
    let mut champion_fitness = initial_fitness;
    let mut improvements = 0;
    for _ in 0..20 {
        let step = evolve_generation(
            &mut rng,
            &champion,
            champion_fitness,
            Fixed::from_ratio(1, 2),
            6,
            locomotion_fitness,
        )
        .expect("non-zero population");
        champion = step.network;
        champion_fitness = step.fitness;
        improvements += usize::from(step.improved);
    }
    (champion, initial_fitness, champion_fitness, improvements)
}

fn main() {
    let (policy_a, initial_a, fitness_a, improvements_a) = evolve(11);
    let (policy_b, initial_b, fitness_b, improvements_b) = evolve(11);
    assert_eq!(policy_a, policy_b, "evolution replay diverged");
    assert_eq!(initial_a, initial_b);
    assert_eq!(fitness_a, fitness_b);
    assert_eq!(improvements_a, improvements_b);
    let body_a = rollout(&policy_a);
    let body_b = rollout(&policy_b);
    assert_eq!(hash_state(&body_a), hash_state(&body_b));
    let floor = floor();
    assert!(body_a
        .positions()
        .iter()
        .all(|&p| (p - floor.point()).dot(floor.normal()) >= Fixed::ZERO));
    assert!(
        fitness_a > initial_a,
        "evolution did not improve displacement: {initial_a:?} -> {fitness_a:?}"
    );
    assert!(
        fitness_a > Fixed::from_ratio(1, 2),
        "evolved crawler did not travel a meaningful distance: {fitness_a:?}"
    );
    println!(
        "neural evolution ok: improvements={improvements_a} displacement_raw={} -> {} policy_hash={:016x} body_hash={:016x}",
        initial_a.raw(),
        fitness_a.raw(),
        hash_state(&policy_a),
        hash_state(&body_a)
    );
}
