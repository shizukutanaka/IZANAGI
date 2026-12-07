//! Load a neural surrogate soft-body controller from SafeTensors bytes and verify that
//! the quantized network drives the same bit-exact body as hand-written Fixed weights.

use izanagi_kit::fixed::Fixed;
use izanagi_kit::neural::{network_from_safetensors, Activation, Layer, Network};
use izanagi_kit::softbody::SoftBody;
use izanagi_kit::vec::Vec2;
use izanagi_kit::world_hash::hash_state;

fn controller_archive() -> Vec<u8> {
    let header = r#"{"policy.weight":{"dtype":"F32","shape":[1,5],"data_offsets":[0,20]},"policy.bias":{"dtype":"F32","shape":[1],"data_offsets":[20,24]}}"#;
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&(header.len() as u64).to_le_bytes());
    bytes.extend_from_slice(header.as_bytes());
    // PyTorch Linear layout [outputs, inputs]. Only the strain sensor
    // (input 4 of centroid x/y + velocity x/y + one strain) drives the muscle.
    for &value in &[0.0_f32, 0.0, 0.0, 0.0, 1.0] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes.extend_from_slice(&0.0_f32.to_le_bytes());
    bytes
}

fn manual_policy() -> Network {
    let mut weights = [Fixed::ZERO; 5];
    weights[4] = Fixed::ONE;
    let layer = Layer::new(5, 1, &weights, &[Fixed::ZERO], Activation::Tanh)
        .expect("manual policy layer is valid");
    Network::new(5, vec![layer]).expect("manual policy network is valid")
}

fn run(policy: &Network) -> SoftBody {
    let mut body = SoftBody::new(&[Vec2::ZERO, Vec2::new(Fixed::from_int(4), Fixed::ZERO)]);
    body.pin(0);
    assert!(body.add_muscle(0, 1, Fixed::from_int(3)));
    for _ in 0..96 {
        assert!(body.step_with_policy(policy, Vec2::ZERO, Fixed::from_ratio(9, 10), 6,));
    }
    body
}

fn main() {
    let archive = controller_archive();
    let loaded = network_from_safetensors(
        &archive,
        &[("policy.weight", "policy.bias", Activation::Tanh)],
    )
    .expect("fixture archive contains a valid policy");
    let manual = manual_policy();
    assert_eq!(loaded, manual);

    let loaded_body = run(&loaded);
    let manual_body = run(&manual);
    assert_eq!(loaded_body, manual_body);
    let hash = hash_state(&loaded_body);
    assert_ne!(hash, hash_state(&SoftBody::new(&[Vec2::ZERO, Vec2::ZERO])));
    println!(
        "neural safetensors ok: layers={} parameters={} hash={hash:016x}",
        loaded.layer_count(),
        loaded.parameter_count()
    );
}
