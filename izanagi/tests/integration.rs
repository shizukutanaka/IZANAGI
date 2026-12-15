//! Integration tests — public API contracts only.
//!
//! These exercise IZANAGI the way a user would: through the crate root.

use izanagi::backend::NullBackend;
use izanagi::{Color, Engine, Key, Rect, Vec2};

#[test]
fn point_lights_use_world_distance_and_leave_depth_and_empty_pixels_intact() {
    use izanagi::render3d::Texture3d;
    use izanagi::{Camera3d, Render3d, Vec3};

    let eye = Vec3::new(3.0, 1.0, -7.0);
    let center = eye + Vec3::X * 2.0;
    let camera = Camera3d::look_at(eye, center, Vec3::Y, std::f32::consts::FRAC_PI_2, 0.1).unwrap();
    let mut view = Render3d::new(8, 4, camera).unwrap();
    let black = Texture3d::new(1, 1, vec![[0; 3]]).unwrap();
    let white = Texture3d::new(1, 1, vec![[255; 3]]).unwrap();
    let size = Vec2::new(4.0, 4.0);
    view.draw_billboard(center, size, &black);
    // Each pixel spans one world unit, screen right points along +Z.
    let light = center + Vec3::Y * 0.5 + Vec3::Z * 1.5;
    view.add_point_light(light, 2.0, Color::rgba(1.0, 0.0, 0.0, 0.5));
    view.add_point_light(light, 1.0, Color::rgba(0.75, 1.0, 0.0, 1.0));
    view.draw_billboard(center, size, &white);
    assert_eq!(view.pixels()[13], Color::rgba(1.0, 1.0, 0.0, 1.0));
    assert_eq!(view.pixels()[12], Color::rgba(0.28125, 0.0, 0.0, 1.0));
    assert_eq!(view.pixels()[11], Color::BLACK);
    assert_eq!(view.pixels()[14], Color::CLEAR);
    view.draw_billboard(eye + Vec3::X, size, &white);
    assert_eq!(view.pixels()[13], Color::WHITE);
}

#[test]
fn static_placements_preserve_texture_order_and_follow_the_view() {
    use izanagi::render3d::{StaticBatch3d, Texture3d, UvMesh3d};
    use izanagi::{Camera3d, Mesh3d, Render3d, Transform3d, Vec3};

    let mesh = Mesh3d::new(vec![-Vec3::X, Vec3::X, Vec3::Y], vec![[0, 1, 2]]).unwrap();
    let layout = UvMesh3d::new(&mesh, &[[Vec2::ZERO, Vec2::X, Vec2::Y]]).unwrap();
    let cutout = Texture3d::from_rgba_cutout(2, 1, vec![[0; 4], [255, 0, 0, 255]]).unwrap();
    let white = Texture3d::new(1, 1, vec![[255; 3]]).unwrap();
    let pose = Transform3d {
        translation: -Vec3::Y * 0.4,
        rotation: Vec3::Y * 0.6,
        scale: Vec3::new(1.5, 1.0, 1.0),
    };
    let instances = [
        (pose, &cutout),
        (pose, &white),
        (Transform3d::default(), &white),
    ];
    let batch = StaticBatch3d::new(&layout, &instances).unwrap();
    let mut previous = Vec::new();
    for z in [3.0, 1.0, 0.6] {
        let camera = Camera3d::look_at(Vec3::Z * z, Vec3::ZERO, Vec3::Y, 1.2, 0.5).unwrap();
        let mut view = Render3d::new(64, 48, camera).unwrap();
        view.light_direction = Vec3::new(1.0, 0.0, z);
        for (transform, texture) in instances {
            view.draw_textured(&layout, transform, texture);
        }
        assert_ne!(view.pixels(), previous);
        previous = view.pixels().to_vec();
        view.clear();
        view.draw_static(&batch);
        assert_eq!(view.pixels(), previous);
    }
    let invalid = Transform3d {
        scale: Vec3::X * f32::INFINITY,
        ..pose
    };
    assert!(StaticBatch3d::new(&layout, &[(invalid, &white)]).is_err());
}

#[test]
fn billboard_and_mesh_cutouts_share_depth_in_either_order() {
    use izanagi::render3d::{Texture3d, UvMesh3d};
    use izanagi::{Camera3d, Mesh3d, Render3d, Transform3d, Vec3};

    let camera =
        Camera3d::look_at(Vec3::ZERO, -Vec3::Z, Vec3::Y, std::f32::consts::FRAC_PI_2, 0.1).unwrap();
    let mut view = Render3d::new(8, 8, camera).unwrap();
    let panel = Mesh3d::new(
        vec![
            Vec3::new(-1.0, 1.0, 0.0),
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
        ],
        vec![[0, 1, 2], [0, 2, 3]],
    )
    .unwrap();
    let uv = [
        [Vec2::ZERO, Vec2::Y, Vec2::new(1.0, 1.0)],
        [Vec2::ZERO, Vec2::new(1.0, 1.0), Vec2::X],
    ];
    let mapped = UvMesh3d::new(&panel, &uv).unwrap();
    let cutout =
        Texture3d::from_rgba_cutout(2, 1, vec![[255, 0, 0, 127], [0, 255, 0, 128]]).unwrap();
    let white = Texture3d::new(1, 1, vec![[255; 3]]).unwrap();
    for near_sprite in [true, false] {
        for near_first in [true, false] {
            view.clear();
            for near in [near_first, !near_first] {
                let distance = if near { 1.0 } else { 2.0 };
                let center = -Vec3::Z * distance;
                let texture = if near { &cutout } else { &white };
                if near == near_sprite {
                    view.draw_billboard(center, Vec2::new(2.0, 2.0) * distance, texture);
                } else {
                    let pose = Transform3d {
                        translation: center,
                        scale: Vec3::new(distance, distance, 1.0),
                        ..Default::default()
                    };
                    view.draw_textured(&mapped, pose, texture);
                }
            }
            // An opaque sprite at the same depth cannot overwrite the green.
            view.draw_billboard(Vec3::new(0.5, 0.0, -1.0), Vec2::new(1.0, 2.0), &white);
            for row in view.pixels().chunks(8) {
                assert_eq!(row[..4], [Color::WHITE; 4]);
                assert_eq!(row[4..], [Color::rgb8(0, 255, 0); 4]);
            }
        }
    }
}

#[test]
fn textured_mesh_shares_depth_and_lighting_with_solid_faces() {
    use izanagi::render3d::{Texture3d, UvMesh3d};
    use izanagi::{Camera3d, Mesh3d, Render3d, Transform3d, Vec3};

    let camera =
        Camera3d::look_at(Vec3::ZERO, -Vec3::Z, Vec3::Y, std::f32::consts::FRAC_PI_2, 0.1).unwrap();
    let mut view = Render3d::new(16, 16, camera).unwrap();
    let mesh = Mesh3d::new(
        vec![
            Vec3::new(-1.0, -1.0, -1.0),
            Vec3::new(9.0, -9.0, -9.0),
            Vec3::new(-1.0, 1.0, -1.0),
        ],
        vec![[0, 1, 2]],
    )
    .unwrap();
    let mapped = UvMesh3d::new(&mesh, &[[Vec2::ZERO, Vec2::X, Vec2::Y]]).unwrap();
    let texture = Texture3d::new(2, 1, vec![[255, 0, 0], [0, 255, 0]]).unwrap();
    view.draw_textured(&mapped, Transform3d::default(), &texture);
    // At x=12.5 the screen weight exceeds 0.5 but perspective u is below 0.5.
    assert_eq!(view.pixels()[15 * 16 + 12], Color::rgb8(255, 0, 0));
    assert_eq!(view.pixels()[15 * 16 + 15], Color::rgb8(0, 255, 0));
    view.draw_mesh(&mesh, Transform3d::default(), Color::WHITE);
    assert_eq!(view.pixels()[15 * 16 + 12], Color::rgb8(255, 0, 0));
    view.clear();
    view.light_direction = -Vec3::Z;
    view.draw_textured(&mapped, Transform3d::default(), &texture);
    assert_eq!(view.pixels()[15 * 16 + 12], Color::rgba(0.3, 0.0, 0.0, 1.0));
}

#[test]
fn mesh_runs_compose_with_the_engine_draw_list() {
    use izanagi::{Camera3d, Draw, Mesh3d, Render3d, Transform3d, Vec3};

    let camera =
        Camera3d::look_at(Vec3::Z * 1.5, Vec3::ZERO, Vec3::Y, std::f32::consts::FRAC_PI_2, 0.1)
            .unwrap();
    let mut view = Render3d::new(12, 8, camera).unwrap();
    let cube = Mesh3d::cube();
    Engine::with_backend(Box::new(NullBackend::new().with_frames(2)))
        .run(|e| {
            view.clear();
            assert!(view.pixels().iter().all(|&p| p == Color::CLEAR));
            view.draw_mesh(&cube, Transform3d::default(), Color::WHITE);
            view.blit(&mut e.render, 3.0, 5.0);
            e.render.text(0.0, 0.0, 1.0, Color::WHITE, "HUD");
            let (_, draws, _) = e.render.drain();
            // The cube covers a centered 4x4 square, one run per row.
            assert_eq!(draws.len(), 5);
            for (row, draw) in draws[..4].iter().enumerate() {
                let Draw::Rect { x, y, w, h, color } = *draw else {
                    panic!("expected a run")
                };
                assert_eq!((x, y, w, h, color), (7.0, 7.0 + row as f32, 4.0, 1.0, Color::WHITE));
            }
            assert!(matches!(draws[4], Draw::Text { .. }));
        })
        .unwrap();
}

#[test]
fn full_game_loop_runs_for_n_frames() {
    let backend = Box::new(NullBackend::new().with_frames(100));
    let mut frames_seen = 0u64;

    Engine::with_backend(backend)
        .run(|e| {
            frames_seen = e.frame();
            e.render.rect(0.0, 0.0, 10.0, 10.0, Color::WHITE);
        })
        .unwrap();

    assert_eq!(frames_seen, 99);
}

#[test]
fn ecs_components_persist_across_frames() {
    let backend = Box::new(NullBackend::new().with_frames(5));
    let mut final_count = 0u64;

    Engine::with_backend(backend)
        .run(|e| {
            if e.frame() == 0 {
                for _ in 0..50 {
                    e.world.spawn();
                }
            }
            final_count = e.world.len();
        })
        .unwrap();

    assert_eq!(final_count, 50);
}

#[test]
fn input_edge_events_clear_between_frames() {
    let backend = Box::new(NullBackend::new().with_frames(3));
    let mut frame_pressed_counts = Vec::new();

    Engine::with_backend(backend)
        .run(|e| {
            if e.frame() == 0 {
                e.input.on_key_down(Key::Space);
            }
            frame_pressed_counts.push(e.input.pressed(Key::Space));
        })
        .unwrap();

    assert_eq!(frame_pressed_counts, vec![true, false, false]);
}

#[test]
fn render_drains_each_frame() {
    let backend = Box::new(NullBackend::new().with_frames(3));
    let mut peak = 0;

    Engine::with_backend(backend)
        .run(|e| {
            for _ in 0..10 {
                e.render.rect(0.0, 0.0, 1.0, 1.0, Color::WHITE);
            }
            peak = peak.max(e.render.len());
        })
        .unwrap();

    // After drain at end of frame, the next frame starts with 0.
    assert_eq!(peak, 10);
}

#[test]
fn collision_with_swept_aabb() {
    let player = Rect::new(0.0, 0.0, 10.0, 10.0);
    let wall = Rect::new(50.0, 0.0, 10.0, 10.0);
    let hit = izanagi::collide::swept_aabb(&player, Vec2::new(100.0, 0.0), &wall);
    assert!(hit.is_some());
    assert!(hit.unwrap().t > 0.0 && hit.unwrap().t < 1.0);
}

#[test]
fn neural_softbody_actuates_through_the_public_engine_api() {
    use izanagi::softbody::{Activation, NeuralLayer, NeuralNetwork};
    use izanagi::SoftBody;

    let mut body = SoftBody::new(&[Vec2::ZERO, Vec2::new(40.0, 0.0)]);
    assert!(body.add_muscle(0, 1, 40.0));
    let layer = NeuralLayer::new(5, 1, &[0.0; 5], &[1.0], Activation::Tanh)
        .expect("integration policy layer shape is valid");
    let policy = NeuralNetwork::new(5, vec![layer]).expect("integration policy shape is valid");

    let before = body.center();
    assert!(body.step_with_policy(&policy, 1.0 / 120.0, Vec2::ZERO));
    assert!(body.muscles()[0].actuation > 0.0);
    assert!(body.muscles()[0].actuated_rest() < 40.0);
    assert_eq!(body.center(), before);
    for _ in 0..30 {
        assert!(body.step_with_policy(&policy, 1.0 / 120.0, Vec2::ZERO));
    }
    assert!(body.center().x != before.x, "the actuated muscle never changed the body");
}

#[test]
fn save_roundtrip_via_temp_file() {
    let dir = std::env::temp_dir();
    let path = dir.join("izanagi_integration_save.dat");
    let payload = b"level=5;hp=80;coins=42";

    izanagi::save::Save::write(&path, 1, payload).unwrap();
    let (version, bytes) = izanagi::save::Save::read(&path).unwrap();

    assert_eq!(version, 1);
    assert_eq!(bytes, payload);

    let _ = std::fs::remove_file(&path);
}

#[test]
fn deterministic_rng_with_seed() {
    let mut a = Engine::new().seed(42);
    let mut b = Engine::new().seed(42);
    let av: Vec<u64> = (0..20).map(|_| a.rng.u64()).collect();
    let bv: Vec<u64> = (0..20).map(|_| b.rng.u64()).collect();
    assert_eq!(av, bv);
}

#[test]
fn audio_plays_and_stops_voices() {
    let backend = Box::new(NullBackend::new().with_frames(5));
    let mut max_voices = 0;

    Engine::with_backend(backend)
        .run(|e| {
            if e.frame() == 0 {
                for i in 0..10 {
                    e.audio.play(&format!("snd-{i}"), 0.5);
                }
            }
            if e.frame() == 2 {
                e.audio.stop_all();
            }
            max_voices = max_voices.max(e.audio.voice_count());
        })
        .unwrap();

    assert_eq!(max_voices, 10);
}

#[test]
fn scene_world_transform_walks_parent_chain() {
    use izanagi::Mat3;

    let mut e = Engine::new();
    let root = e.scene.add();
    let mid = e.scene.add_child(root);
    let leaf = e.scene.add_child(mid);

    e.scene
        .set_local(root, Mat3::translation(Vec2::new(10.0, 0.0)));
    e.scene
        .set_local(mid, Mat3::translation(Vec2::new(20.0, 0.0)));
    e.scene
        .set_local(leaf, Mat3::translation(Vec2::new(5.0, 0.0)));

    let p = e.scene.world(leaf).transform_point(Vec2::ZERO);
    assert!((p.x - 35.0).abs() < 1e-4);
}

#[test]
fn state_machine_pause_and_resume_pattern() {
    use izanagi::state::States;

    #[derive(Clone, Debug, PartialEq)]
    enum S {
        Menu,
        Play,
        Pause,
    }

    let mut s = States::new(S::Menu);
    s.replace(S::Play);
    assert_eq!(*s.current(), S::Play);
    s.push(S::Pause);
    assert_eq!(*s.current(), S::Pause);
    s.pop();
    assert_eq!(*s.current(), S::Play);
}

#[test]
fn assets_in_memory_insert_and_retrieve() {
    let mut e = Engine::new();
    let h = e.assets.insert("sword.png", vec![0xCA, 0xFE, 0xBA, 0xBE]);
    let bytes = e.assets.get(h).unwrap();
    assert_eq!(bytes, &[0xCA, 0xFE, 0xBA, 0xBE]);
}

#[test]
fn engine_quit_exits_loop_immediately() {
    let backend = Box::new(NullBackend::new().with_frames(10_000));
    let mut frames = 0u64;
    Engine::with_backend(backend)
        .run(|e| {
            frames += 1;
            if frames == 5 {
                e.quit();
            }
        })
        .unwrap();
    assert_eq!(frames, 5);
}

// ─── Property-based / stress tests ──────────────────────────────────────────

#[test]
fn property_ecs_spawn_despawn_200_rounds() {
    let mut world = izanagi::World::new();
    #[derive(Debug, PartialEq)]
    struct Hp(i32);
    let mut rng = izanagi::Rng::new(0xFEED);
    let mut alive: Vec<izanagi::Entity> = Vec::new();
    for _ in 0..200 {
        // Spawn or despawn randomly.
        if alive.is_empty() || rng.chance(0.6) {
            let e = world.spawn();
            world.insert(e, Hp(rng.int_range(1, 100)));
            alive.push(e);
        } else {
            let idx = rng.int_range(0, alive.len() as i32) as usize;
            let e = alive.swap_remove(idx);
            world.despawn(e);
            assert_eq!(world.get::<Hp>(e), None);
        }
    }
    assert_eq!(world.len(), alive.len() as u64);
}

#[test]
fn property_rng_no_duplicates_over_1000() {
    let mut rng = izanagi::Rng::new(42);
    let mut seen = std::collections::HashSet::new();
    for _ in 0..1000 {
        seen.insert(rng.u64());
    }
    // xorshift64 has full period; 1000 draws should be unique.
    assert_eq!(seen.len(), 1000);
}

#[test]
fn property_camera_world_screen_roundtrip_200() {
    use izanagi::camera::Camera;
    use izanagi::Vec2;
    let mut rng = izanagi::Rng::new(7);
    let mut cam = Camera::new(800.0, 600.0);
    for _ in 0..200 {
        cam.pos = Vec2::new(rng.range(-500.0, 500.0), rng.range(-500.0, 500.0));
        cam.zoom = rng.range(0.25, 4.0);
        let world = Vec2::new(rng.range(-1000.0, 1000.0), rng.range(-1000.0, 1000.0));
        let screen = cam.world_to_screen(world);
        let back = cam.screen_to_world(screen);
        assert!((back.x - world.x).abs() < 0.1, "x drift {}", (back.x - world.x).abs());
        assert!((back.y - world.y).abs() < 0.1, "y drift {}", (back.y - world.y).abs());
    }
}

#[test]
fn property_tilemap_set_get_200() {
    use izanagi::tilemap::Tilemap;
    let mut map = Tilemap::new(50, 50, 16.0);
    let mut rng = izanagi::Rng::new(99);
    for _ in 0..200 {
        let c = rng.int_range(0, 50);
        let r = rng.int_range(0, 50);
        let id = rng.int_range(1, 10) as u16;
        map.set(c, r, id);
        assert_eq!(map.get(c, r), id);
    }
}

#[test]
fn property_animation_never_panics_200() {
    use izanagi::sprite::{Animation, Frame, Sprite};
    let mut rng = izanagi::Rng::new(55);
    for _ in 0..200 {
        let n = rng.int_range(1, 8) as usize;
        let frames: Vec<Frame> = (0..n)
            .map(|i| Frame {
                sprite: Sprite::from_grid(i as u32, 0, 16, 16),
                duration: rng.range(0.05, 0.5),
            })
            .collect();
        let looping = rng.chance(0.5);
        let mut anim = Animation::new(frames, looping);
        // Advance by a random amount — must never panic.
        anim.tick(rng.range(0.0, 5.0));
    }
}

#[test]
fn property_save_roundtrip_200() {
    let mut rng = izanagi::Rng::new(13);
    for i in 0..200u16 {
        let len = rng.int_range(0, 128) as usize;
        let data: Vec<u8> = (0..len).map(|_| rng.u32() as u8).collect();
        let encoded = izanagi::save::Save::encode(i, &data);
        let (version, decoded) = izanagi::save::Save::parse(&encoded).unwrap();
        assert_eq!(version, i);
        assert_eq!(decoded, data);
    }
}

#[test]
fn property_collision_swept_aabb_200() {
    use izanagi::collide::swept_aabb;
    use izanagi::{Rect, Vec2};
    let mut rng = izanagi::Rng::new(77);
    for _ in 0..200 {
        let a = Rect::new(rng.range(0.0, 100.0), rng.range(0.0, 100.0), 10.0, 10.0);
        let b = Rect::new(rng.range(0.0, 100.0), rng.range(0.0, 100.0), 10.0, 10.0);
        let motion = Vec2::new(rng.range(-50.0, 50.0), rng.range(-50.0, 50.0));
        if let Some(hit) = swept_aabb(&a, motion, &b) {
            assert!(hit.t >= 0.0 && hit.t <= 1.0, "t out of range: {}", hit.t);
        }
    }
}

#[test]
fn physics_composes_with_time_and_the_ecs_mirror_pattern() {
    // The composition the physics module docs prescribe: `Time`'s
    // fixed-step accumulator drives `Physics`, and a game keeps its ECS
    // as the render-facing mirror — each entity stores its body id, and
    // the stepped `Rect` is written back through `World::get_mut`.
    use izanagi::physics::{Body, Physics};
    use izanagi::{Rect, Time, World};

    let mut world = World::new();
    let mut physics = Physics::new();
    physics.add(Body::fixed(Rect::new(-100.0, 100.0, 300.0, 20.0)));

    let entity = world.spawn();
    let ball = physics.add(Body::new(Rect::new(0.0, 0.0, 10.0, 10.0)));
    world.insert(entity, ball);
    world.insert(entity, Rect::new(0.0, 0.0, 10.0, 10.0));

    let mut time = Time::new();
    // advance() clamps 1.0s to 0.25s (15 steps' worth), and the
    // accumulator drains at most 8 steps per frame — the
    // spiral-of-death cap `time` documents. So 8 steps run.
    time.advance(1.0);
    let mut steps = 0;
    while time.fixed_step() {
        physics.step(time.fixed_dt());
        steps += 1;
    }
    assert_eq!(steps, 8);

    let id = *world.get::<usize>(entity).unwrap();
    let stepped = physics.body(id).unwrap().rect;
    if let Some(rect) = world.get_mut::<Rect>(entity) {
        *rect = stepped;
    }
    let mirrored = *world.get::<Rect>(entity).unwrap();
    assert_eq!(mirrored, stepped);
    // 8 semi-implicit steps from rest: g*dt^2 * 8*9/2 = 9.8 units,
    // still well short of the floor (resting y = 90), so not grounded.
    assert!(
        (mirrored.y - 9.8).abs() < 0.5,
        "the ball should have fallen ≈9.8 units: y = {}",
        mirrored.y
    );
    assert!(!physics.body(id).unwrap().grounded);
}
