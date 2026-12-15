//! Replay harness integration.
//!
//! The unit tests in `src/replay.rs` verify `record_trace`, `check_trace`, and
//! `resimulate` with a trivial two-field struct. This file proves the same
//! claims against a simulation built from real kit modules — `Scheduler<u32>`
//! driven by `SplitMix64` — where the interaction between the two creates the
//! genuine replay risk.
//!
//! Three Socratic claims under test:
//!
//! 1. **Trace reproducibility** (`check_trace` round-trip): identical seed +
//!    identical input sequence → `check_trace` returns `Ok(())` every time.
//! 2. **Divergence detection** (fault injection): changing one input at tick K
//!    causes `check_trace` to report a divergence at exactly tick K — proven by
//!    injecting a `SetSpeed` event that was absent from the recorded run.
//! 3. **Rollback fidelity** (`resimulate`): replaying the tail inputs from a
//!    mid-run `Clone` snapshot produces the same final state hash as the
//!    unbroken run, and leaves the snapshot itself unchanged — the invariant
//!    rollback netcode depends on.
//!
//! Deterministic via `SplitMix64`; seeds use the `0xHHHH_HHHH` four-group
//! convention adopted across the test suite.

use izanagi_kit::trace_edit::{self, TraceDiff};
use izanagi_kit::turn::ACTION_COST;
use izanagi_kit::{
    check_trace, check_trace_labeled, decode_trace, encode_trace, first_divergence, hash_state,
    record_trace, record_trace_labeled, resimulate, DetHash, Fnv1a, LabeledDigest, ReplayTrace,
    Scheduler, SplitMix64,
};

const SEED: u64 = 0xD4CE_0501;
const TRIALS: usize = 200;

// ── Simulation types ──────────────────────────────────────────────────────────

/// External input supplied by the caller at each replay tick.
#[derive(Clone)]
enum TickInput {
    /// Advance the turn queue by one step: pop the ready actor, apply a
    /// randomised outcome to `score`, and advance the RNG stream.
    Tick,
    /// Change actor `id`'s speed to `speed` without advancing the queue.
    SetSpeed { id: u32, speed: i32 },
}

/// Simulation state. `Clone`-able for `resimulate`/rollback.
#[derive(Clone)]
struct TickSim {
    sched: Scheduler<u32>,
    rng: SplitMix64,
    /// Accumulated outcome — depends on both turn order and RNG, so any
    /// divergence in either propagates into the hash.
    score: i64,
}

impl TickSim {
    fn new(seed: u64) -> Self {
        let mut sched: Scheduler<u32> = Scheduler::new();
        // Three actors with distinct, fixed speeds so the turn order is
        // non-trivial and consistently interleaved across the whole trace.
        sched.add(0, ACTION_COST);
        sched.add(1, ACTION_COST * 3 / 2); // 1.5× — acts more often than 0
        sched.add(2, ACTION_COST * 2); // 2× — fastest
        TickSim {
            sched,
            rng: SplitMix64::new(seed),
            score: 0,
        }
    }
}

impl DetHash for TickSim {
    fn det_hash(&self, h: &mut Fnv1a) {
        // `Scheduler<u32>` exposes `det_hash` as a plain method (not the
        // `DetHash` trait — it sorts actors by id internally, so the hash is
        // insertion-order-independent and replay-safe).
        self.sched.det_hash(h);
        // `SplitMix64` implements `DetHash` as a trait.
        self.rng.det_hash(h);
        h.write_i64(self.score);
    }
}

fn step(sim: &mut TickSim, input: &TickInput) {
    match input {
        TickInput::Tick => {
            if let Some(id) = sim.sched.next_turn() {
                // A randomised outcome scaled by actor id makes score depend on
                // both *who* acted and *when*, so speed changes cascade
                // visibly into the score (and hence the hash).
                let outcome = sim.rng.below(20) as i64;
                sim.score = sim.score.wrapping_add(outcome * id as i64 + 1);
            }
        }
        TickInput::SetSpeed { id, speed } => {
            sim.sched.set_speed(*id, *speed);
        }
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// Combine two `below(2^31)` draws into a `u64` seed (avoids reaching for
/// platform-dependent constructs while staying within what `SplitMix64`
/// accepts).
fn gen_seed(rng: &mut SplitMix64) -> u64 {
    let hi = rng.below(0x7FFF_FFFF) as u64;
    let lo = rng.below(0x7FFF_FFFF) as u64;
    hi << 32 | lo | 1 // always non-zero; SplitMix64 handles any u64
}

/// Build the canonical mixed input sequence used by several tests below.
fn mixed_inputs(n: usize) -> Vec<TickInput> {
    (0..n)
        .map(|i| {
            if i % 20 == 9 {
                // Inject one speed change every 20 ticks — keeps turn order
                // interesting without drowning out the Tick steps.
                TickInput::SetSpeed {
                    id: (i / 20 % 3) as u32,
                    speed: ACTION_COST + (i * 7) as i32,
                }
            } else {
                TickInput::Tick
            }
        })
        .collect()
}

/// The simulation's subsystem decomposition, in the same order as `TickSim`'s
/// fields. `Scheduler` exposes `det_hash` as an inherent method rather than
/// the trait, so its bytes are folded here and the finished value is recorded
/// under the `scheduler` label.
fn subsystem_digest(sim: &TickSim) -> LabeledDigest {
    let mut digest = LabeledDigest::new();
    let mut scheduler = Fnv1a::new();
    sim.sched.det_hash(&mut scheduler);
    digest
        .add_raw("scheduler", scheduler.finish())
        .add("rng", &sim.rng)
        .add("score", &sim.score);
    digest
}

// ── Tests ─────────────────────────────────────────────────────────────────────

/// Labeled recording keeps the whole-tick checksum available as each digest's
/// root while retaining the per-subsystem hashes underneath it. A faithful
/// labeled replay is accepted, and the ordinary unlabeled trace is unchanged.
#[test]
fn labeled_trace_records_subsystems_alongside_whole_checksum() {
    let inputs = mixed_inputs(80);
    let plain = record_trace(&mut TickSim::new(SEED), &inputs, step);
    let labeled = record_trace_labeled(&mut TickSim::new(SEED), &inputs, step, subsystem_digest);

    assert_eq!(labeled.len(), plain.len());
    for digest in &labeled {
        let labels: Vec<&str> = digest.parts().iter().map(|(label, _)| *label).collect();
        assert_eq!(labels, ["scheduler", "rng", "score"]);
    }

    let repeated = record_trace_labeled(&mut TickSim::new(SEED), &inputs, step, subsystem_digest);
    assert_eq!(
        labeled, repeated,
        "labeled traces must replay bit-identically"
    );
    let roots: Vec<u64> = labeled.iter().map(LabeledDigest::root).collect();
    let repeated_roots: Vec<u64> = repeated.iter().map(LabeledDigest::root).collect();
    assert_eq!(
        roots, repeated_roots,
        "whole-state labeled roots must replay"
    );

    assert_eq!(
        check_trace_labeled(
            &mut TickSim::new(SEED),
            &inputs,
            &labeled,
            step,
            subsystem_digest
        ),
        Ok(()),
        "a faithful labeled replay must be accepted"
    );
    assert_eq!(
        record_trace(&mut TickSim::new(SEED), &inputs, step),
        plain,
        "adding labeled recording must not change the existing flat checksum trace"
    );
}

/// Fault injection localized to one subsystem: after an otherwise normal tick,
/// alter only scheduler state. The first report must name exactly that
/// subsystem and the tick at which it was shifted.
#[test]
fn labeled_check_reports_first_shifted_subsystem_and_tick() {
    const SHIFT_TICK: usize = 17;
    let inputs: Vec<TickInput> = (0..48).map(|_| TickInput::Tick).collect();
    let expected = record_trace_labeled(&mut TickSim::new(SEED), &inputs, step, subsystem_digest);

    // Record the faulty run once so the test proves the injected difference is
    // confined to `scheduler` at the first diverging tick: the tick's RNG draw
    // and score update have already happened identically before the shift.
    let mut actual_tick = 0;
    let actual = record_trace_labeled(
        &mut TickSim::new(SEED),
        &inputs,
        |sim, input| {
            step(sim, input);
            if actual_tick == SHIFT_TICK {
                sim.sched.set_speed(1, ACTION_COST * 7);
            }
            actual_tick += 1;
        },
        subsystem_digest,
    );
    let expected_parts = expected[SHIFT_TICK].parts();
    let actual_parts = actual[SHIFT_TICK].parts();
    assert_ne!(expected_parts[0], actual_parts[0], "scheduler must differ");
    assert_eq!(
        expected_parts[1], actual_parts[1],
        "rng must not differ yet"
    );
    assert_eq!(
        expected_parts[2], actual_parts[2],
        "score must not differ yet"
    );

    let mut check_tick = 0;
    let divergence = check_trace_labeled(
        &mut TickSim::new(SEED),
        &inputs,
        &expected,
        |sim, input| {
            step(sim, input);
            if check_tick == SHIFT_TICK {
                sim.sched.set_speed(1, ACTION_COST * 7);
            }
            check_tick += 1;
        },
        subsystem_digest,
    )
    .expect_err("the scheduler-only shift must be reported");

    assert_eq!(divergence.tick, SHIFT_TICK);
    assert_eq!(divergence.subsystem, "scheduler");
    let report = divergence.to_string();
    assert!(report.contains("tick 17"), "{report}");
    assert!(report.contains("subsystem 'scheduler'"), "{report}");
}

/// Claim 1 (basic round-trip): recording and re-running the same seed + inputs
/// always produces an identical trace.
#[test]
fn replay_trace_is_reproducible_with_scheduler_and_rng() {
    let inputs = mixed_inputs(120);
    let a = record_trace(&mut TickSim::new(SEED), &inputs, step);
    let b = record_trace(&mut TickSim::new(SEED), &inputs, step);
    assert_eq!(a, b, "identical seed + inputs must reproduce the trace");
    assert_eq!(a.len(), inputs.len(), "trace length must match input count");
}

/// `check_trace` round-trip: a faithful replay is always accepted.
#[test]
fn check_trace_accepts_faithful_replay_over_scheduler_state() {
    let inputs: Vec<TickInput> = (0..80).map(|_| TickInput::Tick).collect();
    let expected = record_trace(&mut TickSim::new(SEED), &inputs, step);
    assert_eq!(
        check_trace(&mut TickSim::new(SEED), &inputs, &expected, step),
        Ok(()),
        "check_trace must accept a faithful replay"
    );
}

/// Claim 2 (fault injection): injecting a `SetSpeed` at tick 20 that was
/// absent from the recorded run must cause `check_trace` to report a divergence
/// at exactly tick 20 — not before, not silently, not at a later tick.
#[test]
fn check_trace_detects_divergence_at_the_mutated_tick() {
    let mut inputs: Vec<TickInput> = (0..60).map(|_| TickInput::Tick).collect();
    let expected = record_trace(&mut TickSim::new(SEED), &inputs, step);

    // Poison tick 20 with a speed change that was not in the original.
    inputs[20] = TickInput::SetSpeed {
        id: 1,
        speed: ACTION_COST * 3,
    };
    match check_trace(&mut TickSim::new(SEED), &inputs, &expected, step) {
        Err(d) => assert_eq!(
            d.tick,
            20,
            "divergence must be at the mutated tick, not at {tick}",
            tick = d.tick
        ),
        Ok(()) => panic!("check_trace accepted a replay with a mutated input at tick 20"),
    }
}

/// A second fault-injection variant: mutating a later tick (tick 40) produces
/// a divergence there, confirming the detection is tick-accurate, not just
/// "some divergence somewhere".
#[test]
fn check_trace_divergence_is_tick_accurate_not_just_present() {
    let mut inputs: Vec<TickInput> = (0..80).map(|_| TickInput::Tick).collect();
    let expected = record_trace(&mut TickSim::new(SEED), &inputs, step);

    inputs[40] = TickInput::SetSpeed {
        id: 2,
        speed: ACTION_COST / 4 + 1,
    };
    match check_trace(&mut TickSim::new(SEED), &inputs, &expected, step) {
        Err(d) => assert_eq!(
            d.tick,
            40,
            "divergence must be at the injected tick 40, not {tick}",
            tick = d.tick
        ),
        Ok(()) => panic!("check_trace accepted a replay with a mutated input at tick 40"),
    }
}

/// Claim 3 (rollback fidelity): `resimulate` from a mid-run snapshot produces
/// the same final state hash as the unbroken inline run.
#[test]
fn resimulate_from_snapshot_matches_inline_continuation() {
    let inputs = mixed_inputs(100);
    const SNAP_TICK: usize = 30;

    // Inline run: advance to SNAP_TICK, take a snapshot, finish.
    let mut inline = TickSim::new(SEED);
    for input in &inputs[..SNAP_TICK] {
        step(&mut inline, input);
    }
    let snapshot = inline.clone();
    for input in &inputs[SNAP_TICK..] {
        step(&mut inline, input);
    }
    let inline_final = hash_state(&inline);

    // Rollback path: resimulate the tail from the snapshot.
    let rolled = resimulate(&snapshot, &inputs[SNAP_TICK..], step);
    assert_eq!(
        hash_state(&rolled),
        inline_final,
        "resimulate must produce the same final state as the inline continuation"
    );
}

/// `resimulate` must not mutate the snapshot it was given — the caller must be
/// able to re-use the same snapshot for multiple rollback attempts.
#[test]
fn resimulate_leaves_snapshot_state_unchanged() {
    let inputs: Vec<TickInput> = (0..50).map(|_| TickInput::Tick).collect();
    const SNAP_TICK: usize = 20;

    let mut sim = TickSim::new(SEED);
    for input in &inputs[..SNAP_TICK] {
        step(&mut sim, input);
    }
    let snap_hash_before = hash_state(&sim);

    let _rolled = resimulate(&sim, &inputs[SNAP_TICK..], step);

    assert_eq!(
        hash_state(&sim),
        snap_hash_before,
        "resimulate must not mutate the snapshot"
    );
}

/// Two simulations that differ only in one actor's initial speed diverge
/// immediately — `first_divergence` reports a mismatch somewhere in the trace.
/// This confirms that the hash actually captures scheduler energy/speed state.
#[test]
fn different_actor_speeds_cause_trace_divergence() {
    let inputs: Vec<TickInput> = (0..60).map(|_| TickInput::Tick).collect();

    let trace_a = record_trace(&mut TickSim::new(SEED), &inputs, step);

    // Sim B: override actor 2's speed to 5×, altering the turn order.
    let mut sim_b = TickSim::new(SEED);
    sim_b.sched.set_speed(2, ACTION_COST * 5);
    let trace_b = record_trace(&mut sim_b, &inputs, step);

    assert!(
        first_divergence(&trace_a, &trace_b).is_err(),
        "different actor speeds must produce diverging hash traces"
    );
}

/// Property (200 random seeds × random input lengths): `check_trace` always
/// accepts a faithful replay — no seed or sequence length causes a spurious
/// divergence in an unmodified replay.
#[test]
fn replay_check_is_consistent_over_random_seeds_and_inputs() {
    let mut rng = SplitMix64::new(0x0C4E_4B05);
    for _ in 0..TRIALS {
        let n = rng.range(20, 80) as usize;
        let inputs: Vec<TickInput> = (0..n)
            .map(|_| {
                if rng.below(5) == 0 {
                    TickInput::SetSpeed {
                        id: rng.below(3),
                        speed: ACTION_COST + rng.below(200) as i32,
                    }
                } else {
                    TickInput::Tick
                }
            })
            .collect();
        let seed = gen_seed(&mut rng);
        let expected = record_trace(&mut TickSim::new(seed), &inputs, step);
        assert_eq!(
            check_trace(&mut TickSim::new(seed), &inputs, &expected, step),
            Ok(()),
            "replay round-trip must always be consistent (seed={seed:#x})"
        );
    }
}

/// Property (200 random seeds): `resimulate` from a randomly chosen snapshot
/// tick always matches the inline continuation — `Clone` faithfully captures
/// all relevant simulation state regardless of how much time has passed.
#[test]
fn resimulate_fidelity_holds_over_random_snapshot_ticks() {
    let mut rng = SplitMix64::new(0x074E_C505);
    for _ in 0..TRIALS {
        let n = rng.range(40, 100) as usize;
        let snap_at = rng.below(n as u32 / 2) as usize + 5;
        let inputs: Vec<TickInput> = (0..n).map(|_| TickInput::Tick).collect();
        let seed = gen_seed(&mut rng);

        // Inline run.
        let mut inline = TickSim::new(seed);
        for input in &inputs[..snap_at] {
            step(&mut inline, input);
        }
        let snapshot = inline.clone();
        for input in &inputs[snap_at..] {
            step(&mut inline, input);
        }

        // Rollback path.
        let rolled = resimulate(&snapshot, &inputs[snap_at..], step);
        assert_eq!(
            hash_state(&rolled),
            hash_state(&inline),
            "resimulate must match inline continuation (seed={seed:#x}, snap_at={snap_at})"
        );
    }
}

// ── Persistent trace format ─────────────────────────────────────────────
//
// The format's reason to exist: a trace recorded in one run must still
// verify in another. These tests close the loop against the real
// `Scheduler` sim — record, encode each `TickInput` to its byte frame,
// persist to bytes, decode, rebuild the inputs from the frames alone, and
// let `check_trace` judge the result. The frame codec below is the
// caller's half of the format contract (the kit stores opaque frames).

/// Encode one `TickInput` to its persistent frame: tag 0 = `Tick`;
/// tag 1 = `SetSpeed`, followed by `id` and `speed` as LE `u32`/`i32`.
fn encode_input(input: &TickInput) -> Vec<u8> {
    match input {
        TickInput::Tick => vec![0],
        TickInput::SetSpeed { id, speed } => {
            let mut frame = vec![1];
            frame.extend_from_slice(&id.to_le_bytes());
            frame.extend_from_slice(&speed.to_le_bytes());
            frame
        }
    }
}

/// Inverse of [`encode_input`]; test-only, so a malformed frame is a panic
/// here rather than a format error.
fn decode_input(frame: &[u8]) -> TickInput {
    match frame[0] {
        0 => TickInput::Tick,
        1 => TickInput::SetSpeed {
            id: u32::from_le_bytes(frame[1..5].try_into().unwrap()),
            speed: i32::from_le_bytes(frame[5..9].try_into().unwrap()),
        },
        tag => panic!("unknown input frame tag {tag}"),
    }
}

/// Claim 4 (persistence): a recorded trace that goes through
/// `encode_trace` → bytes → `decode_trace` still verifies with
/// `check_trace`, driven only by the decoded seed, frames, and hashes.
#[test]
fn persisted_trace_verifies_after_roundtrip_through_bytes() {
    let inputs = mixed_inputs(120);
    let expected = record_trace(&mut TickSim::new(SEED), &inputs, step);
    let stored = ReplayTrace {
        seed: SEED,
        inputs: inputs.iter().map(encode_input).collect(),
        expected,
    };

    let bytes = encode_trace(&stored);
    let decoded = decode_trace(&bytes).expect("a trace we wrote must decode");
    assert_eq!(decoded, stored, "the stored trace must round-trip exactly");

    let rebuilt: Vec<TickInput> = decoded.inputs.iter().map(|f| decode_input(f)).collect();
    assert_eq!(
        check_trace(
            &mut TickSim::new(decoded.seed),
            &rebuilt,
            &decoded.expected,
            step
        ),
        Ok(()),
        "check_trace must accept a replay driven only by the persisted trace"
    );
}

/// Claim 5 (persistence keeps its teeth): corrupting one expected hash in
/// the *stored* trace makes `check_trace` report a divergence at exactly
/// that tick after the byte round-trip — the persisted form localizes a
/// desync just as precisely as the in-memory one.
#[test]
fn persisted_trace_with_tampered_hash_diverges_at_that_tick() {
    let inputs = mixed_inputs(60);
    let expected = record_trace(&mut TickSim::new(SEED), &inputs, step);
    let mut stored = ReplayTrace {
        seed: SEED,
        inputs: inputs.iter().map(encode_input).collect(),
        expected,
    };
    stored.expected[25] ^= 0xFFFF;

    let decoded = decode_trace(&encode_trace(&stored)).expect("tampered trace still decodes");
    let rebuilt: Vec<TickInput> = decoded.inputs.iter().map(|f| decode_input(f)).collect();
    match check_trace(
        &mut TickSim::new(decoded.seed),
        &rebuilt,
        &decoded.expected,
        step,
    ) {
        Err(d) => assert_eq!(d.tick, 25, "divergence must be at the tampered tick"),
        Ok(()) => panic!("check_trace accepted a persisted trace with a tampered hash"),
    }
}

/// Claim 6 (trace editing): over the real Scheduler + SplitMix64 sim, a
/// stored trace can be truncated, forked and diffed through
/// `trace_edit` — the truncated prefix still verifies with `check_trace`,
/// a fork that injects a speed change agrees with the original up to the
/// branch tick, and `diff` names exactly that tick with both hashes.
#[test]
fn edited_traces_stay_verifiable_over_the_scheduler_sim() {
    let inputs = mixed_inputs(80);
    let expected = record_trace(&mut TickSim::new(SEED), &inputs, step);
    let bytes = encode_trace(&ReplayTrace {
        seed: SEED,
        inputs: inputs.iter().map(encode_input).collect(),
        expected: expected.clone(),
    });

    let cut = decode_trace(&trace_edit::truncate(&bytes, 30).expect("valid trace"))
        .expect("truncate writes a valid trace");
    let rebuilt: Vec<TickInput> = cut.inputs.iter().map(|f| decode_input(f)).collect();
    assert_eq!(rebuilt.len(), 30);
    assert_eq!(
        check_trace(&mut TickSim::new(cut.seed), &rebuilt, &cut.expected, step),
        Ok(())
    );

    let branch = 40;
    let suffix: Vec<Vec<u8>> = std::iter::once(TickInput::SetSpeed {
        id: 2,
        speed: ACTION_COST * 5,
    })
    .chain(inputs[branch + 1..].iter().cloned())
    .map(|i| encode_input(&i))
    .collect();
    let forked = trace_edit::fork(&bytes, branch, TickSim::new(SEED), &suffix, |s, f| {
        step(s, &decode_input(f))
    })
    .expect("the recorded prefix replays");
    let f = decode_trace(&forked).expect("fork writes a valid trace");
    assert_eq!(f.expected[..branch], expected[..branch]);
    assert_eq!(f.expected.len(), expected.len());
    assert_eq!(
        trace_edit::diff(&bytes, &forked).expect("both decode"),
        Some(TraceDiff {
            tick: branch,
            left: Some(expected[branch]),
            right: Some(f.expected[branch]),
        })
    );
    assert_eq!(trace_edit::diff(&forked, &forked), Ok(None));
}

/// Closed-loop neural surrogate soft bodies replay through the same harness: sensing,
/// fixed-point inference, actuation, Verlet integration and relaxation are all
/// part of the hashed state transition rather than an unverified side channel.
#[test]
fn neural_softbody_closed_loop_replays_bit_identically() {
    use izanagi_kit::fixed::Fixed;
    use izanagi_kit::neural::{Activation, Layer, Network};
    use izanagi_kit::softbody::SoftBody;
    use izanagi_kit::vec::Vec2;

    #[derive(Clone)]
    struct SoftSim {
        body: SoftBody,
        policy: Network,
    }

    impl DetHash for SoftSim {
        fn det_hash(&self, h: &mut Fnv1a) {
            self.body.det_hash(h);
            self.policy.det_hash(h);
        }
    }

    fn policy(muscles: usize) -> Network {
        let inputs = 4 + muscles;
        let mut weights = vec![Fixed::ZERO; inputs * muscles];
        for muscle in 0..muscles {
            weights[muscle * inputs + 4 + muscle] = Fixed::ONE;
        }
        let layer = Layer::new(
            inputs,
            muscles,
            &weights,
            &vec![Fixed::ZERO; muscles],
            Activation::Tanh,
        )
        .expect("integration policy layer shape is valid");
        Network::new(inputs, vec![layer]).expect("integration policy shape is valid")
    }

    fn build() -> SoftSim {
        let mut body = SoftBody::grid(3, 3, Fixed::from_int(2));
        body.pin(0);
        body.pin(2);
        let policy = policy(body.muscle_count());
        SoftSim { body, policy }
    }

    fn soft_step(sim: &mut SoftSim, _input: &()) {
        let gravity = Vec2::new(Fixed::ZERO, Fixed::from_ratio(1, 8));
        assert!(sim
            .body
            .step_with_policy(&sim.policy, gravity, Fixed::from_ratio(9, 10), 4));
    }

    let inputs = vec![(); 48];
    let a = record_trace(&mut build(), &inputs, soft_step);
    let b = record_trace(&mut build(), &inputs, soft_step);
    assert_eq!(a, b);
    assert_eq!(
        check_trace(&mut build(), &inputs, &a, soft_step),
        Ok(()),
        "closed-loop neural surrogate soft-body replay diverged"
    );
}
