//! Neural surrogate soft-body — a cloth-like muscle lattice driven by a tiny neural
//! strain-feedback controller.
//!
//! Each muscle strain is one network input and that muscle's actuator is the
//! corresponding output, with endpoint contact-normal input adding contraction
//! after local floor, post or capsule-rail contact. A stretched muscle
//! contracts; a compressed muscle relaxes while the lattice lands on
//! frictioned static geometry. The example
//! is deterministic per machine because integration uses a scripted fixed
//! timestep, and it exits headlessly after 180 frames.

use izanagi::softbody::{
    Activation, CollisionCapsule, CollisionCircle, CollisionPlane, CollisionShape, NeuralLayer,
    NeuralNetwork, SoftBody,
};
use izanagi::{Color, Engine, Vec2};

fn strain_feedback_policy(muscles: usize) -> NeuralNetwork {
    let inputs = 7 + 4 * muscles;
    let mut weights = vec![0.0; inputs * muscles];
    for muscle in 0..muscles {
        let base = 7 + 4 * muscle;
        // Endpoint contact normal y is base + 3; upward contact normals add a
        // positive contraction bias through this negative weight.
        weights[muscle * inputs + base + 3] = -0.5;
        weights[muscle * inputs + base] = 1.0;
    }
    let layer = NeuralLayer::new(inputs, muscles, &weights, &vec![0.0; muscles], Activation::Tanh)
        .expect("demo policy shape is valid");
    NeuralNetwork::new(inputs, vec![layer]).expect("demo network shape is valid")
}

fn main() {
    let mut body = SoftBody::grid(8, 6, 28.0);
    let policy = strain_feedback_policy(body.muscle_count());
    let gravity = Vec2::new(0.0, 180.0);
    let floor = CollisionPlane::new(Vec2::new(0.0, 200.0), Vec2::new(0.0, -1.0), 0.35)
        .expect("floor plane is valid");
    let post =
        CollisionCircle::new(Vec2::new(98.0, 170.0), 20.0, 0.45).expect("post circle is valid");
    let rail = CollisionCapsule::new(Vec2::new(24.0, 150.0), Vec2::new(172.0, 150.0), 6.0, 0.3)
        .expect("capsule rail is valid");
    let shapes = [
        CollisionShape::from(floor),
        CollisionShape::from(post),
        CollisionShape::from(rail),
    ];
    let initial_center = body.center();
    let initial_fingerprint = body
        .positions()
        .iter()
        .map(|p| p.x.to_bits() as u64 ^ ((p.y.to_bits() as u64) << 32))
        .fold(0_u64, |acc, x| acc.wrapping_mul(1099511628211).wrapping_add(x));

    Engine::new()
        .run(|e| {
            if e.frame() == 0 {
                e.render.resize(640, 480);
                e.render.set_clear(Color::rgb8(7, 8, 18));
            }
            let accepted = body.step_with_muscle_contact_policy_and_shapes(
                &policy,
                1.0 / 120.0,
                gravity,
                &shapes,
            );
            assert!(accepted);

            e.render.line(
                20.0,
                50.0 + floor.point().y,
                620.0,
                50.0 + floor.point().y,
                3.0,
                Color::rgb8(70, 80, 110),
            );
            e.render.circle(
                80.0 + post.center().x,
                50.0 + post.center().y,
                post.radius(),
                Color::rgb8(120, 96, 150),
            );
            e.render.line(
                80.0 + rail.a().x,
                50.0 + rail.a().y,
                80.0 + rail.b().x,
                50.0 + rail.b().y,
                rail.radius() * 2.0,
                Color::rgb8(92, 132, 150),
            );
            for endpoint in [rail.a(), rail.b()] {
                e.render.circle(
                    80.0 + endpoint.x,
                    50.0 + endpoint.y,
                    rail.radius(),
                    Color::rgb8(92, 132, 150),
                );
            }
            let positions = body.positions();
            for muscle in body.muscles() {
                let a = positions[muscle.a];
                let b = positions[muscle.b];
                let strain = body.strain(muscle).clamp(-1.0, 1.0);
                let hot = ((strain.abs() * 180.0) as u8).min(180);
                let color = if muscle.actuation >= 0.0 {
                    Color::rgb8(80 + hot / 2, 170, 255 - hot / 3)
                } else {
                    Color::rgb8(255 - hot / 3, 120 + hot / 3, 80)
                };
                e.render
                    .line(80.0 + a.x, 50.0 + a.y, 80.0 + b.x, 50.0 + b.y, 2.0, color);
            }
            for &p in &positions {
                e.render
                    .rect(78.0 + p.x, 48.0 + p.y, 4.0, 4.0, Color::rgb8(230, 240, 255));
            }

            if e.frame() >= 179 {
                e.quit();
            }
        })
        .expect("example runs headless");

    let final_center = body.center();
    let final_fingerprint = body
        .positions()
        .iter()
        .map(|p| p.x.to_bits() as u64 ^ ((p.y.to_bits() as u64) << 32))
        .fold(0_u64, |acc, x| acc.wrapping_mul(1099511628211).wrapping_add(x));
    assert_ne!(initial_fingerprint, final_fingerprint, "soft body did not move");
    assert!(final_center.y > initial_center.y, "gravity did not deform the lattice");
    assert!(
        body.positions()
            .iter()
            .all(|p| p.y <= floor.point().y + 0.001),
        "lattice fell through the floor"
    );
    assert!(
        body.positions()
            .iter()
            .all(|&p| (p - post.center()).len() >= post.radius() - 0.1),
        "lattice penetrated the rounded post"
    );
    assert!(
        body.positions().iter().all(|&p| {
            let clamped_x = p.x.clamp(rail.a().x, rail.b().x);
            let closest = Vec2::new(clamped_x, rail.a().y);
            (p - closest).len() >= rail.radius() - 0.1
        }),
        "lattice penetrated the capsule rail"
    );
    println!(
        "neural surrogate soft-body ok: particles={} muscles={} center=({:.2}, {:.2})",
        body.particle_count(),
        body.muscle_count(),
        final_center.x,
        final_center.y
    );
}
