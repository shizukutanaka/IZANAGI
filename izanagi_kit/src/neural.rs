//! Deterministic fixed-point feed-forward neural networks.
//!
//! A neural controller cannot join a lockstep simulation while it depends on
//! `f32`/`f64`, platform SIMD intrinsic ordering, or an external runtime. This
//! module is the small inference substrate that can: dense layers evaluated in
//! Q16.16 [`Fixed`], integer-only accumulation, and saturating activation
//! functions. It is inference-only by design — training belongs offline, and
//! the trained weights are quantised into `Fixed` before they reach the
//! simulation.
//!
//! Weights are row-major by output neuron: neuron `o` reads
//! `weights[o * inputs + i]`. Dot products accumulate the exact Q32 products
//! in `i128` and round once at the end, rather than rounding every
//! multiplication; the trace remains a pure function of weights and inputs.
//!
//! ```
//! use izanagi_kit::fixed::Fixed;
//! use izanagi_kit::neural::{Activation, Layer, Network};
//!
//! // One neuron: tanh(x/2 + 1/4).
//! let layer = Layer::new(
//!     1,
//!     1,
//!     &[Fixed::from_ratio(1, 2)],
//!     &[Fixed::from_ratio(1, 4)],
//!     Activation::Tanh,
//! )
//! .expect("valid layer");
//! let net = Network::new(1, vec![layer]).expect("valid network");
//! let out = net.eval(&[Fixed::ONE]).expect("input width matches");
//! assert!(out[0] > Fixed::ZERO && out[0] < Fixed::ONE);
//! ```

use crate::fixed::Fixed;
use crate::world_hash::{DetHash, Fnv1a};

/// Activation applied to each neuron output.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Activation {
    /// Leave the affine neuron value unchanged.
    Identity,
    /// Hyperbolic tangent, saturating smoothly to `[-1, 1]`.
    Tanh,
    /// Rectified linear unit: negative values become zero.
    Relu,
}

impl Activation {
    /// Apply the activation to one affine neuron value.
    pub fn apply(self, x: Fixed) -> Fixed {
        match self {
            Activation::Identity => x,
            Activation::Tanh => tanh(x),
            Activation::Relu => x.max(Fixed::ZERO),
        }
    }
}

impl DetHash for Activation {
    fn det_hash(&self, h: &mut Fnv1a) {
        let tag = match self {
            Activation::Identity => 0,
            Activation::Tanh => 1,
            Activation::Relu => 2,
        };
        h.write_u8(tag);
    }
}

/// Saturating hyperbolic tangent in Q16.16.
///
/// Computed as `(e^(2x) − 1) / (e^(2x) + 1)`. `Fixed::exp` already saturates,
/// which gives the right asymptotes: very negative inputs approach `-1`, very
/// positive inputs approach `1`, and no input can produce NaN or infinity.
pub fn tanh(x: Fixed) -> Fixed {
    // Past ±8 the nearest Q16.16 value is indistinguishable from the
    // asymptote, and `Fixed::exp` has already saturated there.
    if x >= Fixed::from_int(8) {
        return Fixed::ONE;
    }
    if x <= Fixed::from_int(-8) {
        return Fixed::from_int(-1);
    }
    let e = (x + x).exp();
    (e - Fixed::ONE).div(e + Fixed::ONE)
}

/// Convert an exact Q32 accumulator to Q16.16 with the same floor rounding as
/// [`Fixed::mul`], saturating to the representable Q16.16 range.
fn fixed_from_wide(raw: i128) -> Fixed {
    let shifted = raw >> 16;
    if shifted > i32::MAX as i128 {
        Fixed::MAX
    } else if shifted < i32::MIN as i128 {
        Fixed::MIN
    } else {
        Fixed::from_raw(shifted as i32)
    }
}

/// One dense neural-network layer.
///
/// `weights` is row-major with `outputs` rows and `inputs` columns. Its length
/// must be exactly `inputs * outputs`; `biases` must have `outputs` entries.
/// Invalid shapes are unrepresentable because [`Layer::new`] returns `None`.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    inputs: usize,
    outputs: usize,
    weights: Vec<Fixed>,
    biases: Vec<Fixed>,
    activation: Activation,
}

impl Layer {
    /// Construct a dense layer, or return `None` when the weight or bias
    /// lengths do not match the declared shape.
    pub fn new(
        inputs: usize,
        outputs: usize,
        weights: &[Fixed],
        biases: &[Fixed],
        activation: Activation,
    ) -> Option<Layer> {
        if weights.len() != inputs.saturating_mul(outputs) || biases.len() != outputs {
            return None;
        }
        Some(Layer {
            inputs,
            outputs,
            weights: weights.to_vec(),
            biases: biases.to_vec(),
            activation,
        })
    }

    /// Number of input values this layer consumes.
    pub fn inputs(&self) -> usize {
        self.inputs
    }

    /// Number of output values this layer produces.
    pub fn outputs(&self) -> usize {
        self.outputs
    }

    /// Row-major weights, `outputs * inputs` entries.
    pub fn weights(&self) -> &[Fixed] {
        &self.weights
    }

    /// One bias per output neuron.
    pub fn biases(&self) -> &[Fixed] {
        &self.biases
    }

    /// Activation applied after each affine output.
    pub fn activation(&self) -> Activation {
        self.activation
    }

    /// Evaluate the layer. Returns `None` when `input.len() != inputs`.
    pub fn eval(&self, input: &[Fixed]) -> Option<Vec<Fixed>> {
        if input.len() != self.inputs {
            return None;
        }
        let mut out = Vec::with_capacity(self.outputs);
        for o in 0..self.outputs {
            let mut sum = (self.biases[o].raw() as i128) << 16;
            for (i, &x) in input.iter().enumerate() {
                sum += self.weights[o * self.inputs + i].raw() as i128 * x.raw() as i128;
            }
            out.push(self.activation.apply(fixed_from_wide(sum)));
        }
        Some(out)
    }
}

impl DetHash for Layer {
    fn det_hash(&self, h: &mut Fnv1a) {
        h.write_u64(self.inputs as u64);
        h.write_u64(self.outputs as u64);
        self.activation.det_hash(h);
        for &w in &self.weights {
            w.det_hash(h);
        }
        for &b in &self.biases {
            b.det_hash(h);
        }
    }
}

/// A feed-forward network: an input width plus an ordered chain of dense
/// layers. Empty chains are valid identities, which makes network composition
/// and tests of shape validation simpler; the useful cases have at least one.
#[derive(Clone, Debug, PartialEq)]
pub struct Network {
    input_width: usize,
    layers: Vec<Layer>,
}

impl Network {
    /// Construct a network, or return `None` when a layer's input width does
    /// not match the width produced by the layer before it.
    pub fn new(input_width: usize, layers: Vec<Layer>) -> Option<Network> {
        let mut width = input_width;
        for layer in &layers {
            if layer.inputs() != width {
                return None;
            }
            width = layer.outputs();
        }
        Some(Network {
            input_width,
            layers,
        })
    }

    /// Number of input values the first layer consumes.
    pub fn input_width(&self) -> usize {
        self.input_width
    }

    /// Number of output values the last layer produces. An empty network is
    /// the identity, so this is then the input width.
    pub fn output_width(&self) -> usize {
        self.layers.last().map_or(self.input_width, Layer::outputs)
    }

    /// Number of dense layers.
    pub fn layer_count(&self) -> usize {
        self.layers.len()
    }

    /// Layers in evaluation order.
    pub fn layers(&self) -> &[Layer] {
        &self.layers
    }

    /// Total weights plus biases in the network.
    pub fn parameter_count(&self) -> usize {
        self.layers
            .iter()
            .map(|l| l.weights().len() + l.biases().len())
            .sum()
    }

    /// Evaluate every layer in order. Returns `None` when `input.len()` is not
    /// the network's declared input width.
    pub fn eval(&self, input: &[Fixed]) -> Option<Vec<Fixed>> {
        if input.len() != self.input_width {
            return None;
        }
        let mut values = input.to_vec();
        for layer in &self.layers {
            values = layer.eval(&values)?;
        }
        Some(values)
    }
}

impl DetHash for Network {
    fn det_hash(&self, h: &mut Fnv1a) {
        h.write_u64(self.input_width as u64);
        h.write_u64(self.layers.len() as u64);
        for layer in &self.layers {
            layer.det_hash(h);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world_hash::hash_state;

    fn f(num: i32, den: i32) -> Fixed {
        Fixed::from_ratio(num, den)
    }

    #[test]
    fn identity_layer_matches_affine_arithmetic() {
        // y0 = 2*x0 - x1 + 1/2, y1 = -x0 + 3*x1 - 1/4.
        let layer = Layer::new(
            2,
            2,
            &[
                Fixed::from_int(2),
                Fixed::from_int(-1),
                Fixed::from_int(-1),
                Fixed::from_int(3),
            ],
            &[f(1, 2), f(-1, 4)],
            Activation::Identity,
        )
        .expect("shape is valid");
        let out = layer
            .eval(&[Fixed::from_int(3), Fixed::from_int(2)])
            .expect("input width matches");
        assert_eq!(out[0], f(9, 2));
        assert_eq!(out[1], f(11, 4));
        assert_eq!(layer.inputs(), 2);
        assert_eq!(layer.outputs(), 2);
        assert_eq!(layer.weights().len(), 4);
        assert_eq!(layer.biases().len(), 2);
        assert_eq!(layer.activation(), Activation::Identity);
    }

    #[test]
    fn exact_i128_accumulation_avoids_per_product_rounding() {
        // Four products of 0.5*0.5. Per-product Q16 floor accumulation loses a
        // quantum at each term in the worst case; exact accumulation rounds once.
        let layer = Layer::new(
            4,
            1,
            &[f(1, 2), f(1, 2), f(1, 2), f(1, 2)],
            &[Fixed::ZERO],
            Activation::Identity,
        )
        .expect("shape is valid");
        let out = layer
            .eval(&[f(1, 2), f(1, 2), f(1, 2), f(1, 2)])
            .expect("input width matches");
        assert_eq!(out[0], Fixed::ONE);
    }

    #[test]
    fn tanh_tracks_f64_and_saturates() {
        for &(num, den) in &[(0, 1), (1, 4), (1, 2), (1, 1), (3, 2), (-3, 4), (-2, 1)] {
            let x = f(num, den);
            let got = tanh(x);
            let oracle =
                Fixed::from_ratio(((x.raw() as f64 / 65536.0).tanh() * 65536.0) as i32, 65536);
            assert!(
                (got - oracle).abs() < f(2, 100),
                "tanh({x:?}) = {got:?}, oracle {oracle:?}"
            );
        }
        assert_eq!(tanh(Fixed::from_int(1000)), Fixed::ONE);
        assert_eq!(tanh(Fixed::from_int(-1000)), Fixed::from_int(-1));
        assert_eq!(tanh(Fixed::ZERO), Fixed::ZERO);
    }

    #[test]
    fn relu_and_identity_are_exact() {
        assert_eq!(Activation::Relu.apply(f(-3, 2)), Fixed::ZERO);
        assert_eq!(Activation::Relu.apply(f(3, 2)), f(3, 2));
        assert_eq!(Activation::Identity.apply(f(-3, 2)), f(-3, 2));
    }

    #[test]
    fn invalid_shapes_are_rejected() {
        assert!(Layer::new(
            2,
            2,
            &[Fixed::ZERO],
            &[Fixed::ZERO, Fixed::ZERO],
            Activation::Identity
        )
        .is_none());
        assert!(Layer::new(2, 1, &[Fixed::ZERO, Fixed::ZERO], &[], Activation::Identity).is_none());
        let l2 = Layer::new(
            2,
            1,
            &[Fixed::ONE, Fixed::ONE],
            &[Fixed::ZERO],
            Activation::Identity,
        )
        .expect("shape is valid");
        let l3 = Layer::new(
            3,
            1,
            &[Fixed::ONE, Fixed::ONE, Fixed::ONE],
            &[Fixed::ZERO],
            Activation::Identity,
        )
        .expect("shape is valid");
        assert!(Network::new(2, vec![l2, l3]).is_none());
    }

    #[test]
    fn network_chains_layers_and_reports_shape() {
        let hidden = Layer::new(
            2,
            2,
            &[Fixed::ONE, Fixed::ZERO, Fixed::ZERO, Fixed::ONE],
            &[f(1, 2), f(-1, 2)],
            Activation::Relu,
        )
        .expect("shape is valid");
        let output = Layer::new(
            2,
            1,
            &[f(1, 2), f(1, 2)],
            &[Fixed::ZERO],
            Activation::Identity,
        )
        .expect("shape is valid");
        let net = Network::new(2, vec![hidden, output]).expect("chain is valid");
        assert_eq!(net.input_width(), 2);
        assert_eq!(net.output_width(), 1);
        assert_eq!(net.layer_count(), 2);
        assert_eq!(net.layers().len(), 2);
        assert_eq!(net.parameter_count(), 4 + 2 + 2 + 1);
        let out = net
            .eval(&[Fixed::ONE, Fixed::ONE])
            .expect("input width matches");
        assert_eq!(out, vec![Fixed::ONE]);
        assert!(net.eval(&[Fixed::ONE]).is_none());
    }

    #[test]
    fn empty_network_is_the_identity() {
        let net = Network::new(2, Vec::new()).expect("empty chain is valid");
        let input = vec![Fixed::ONE, f(-1, 2)];
        assert_eq!(net.eval(&input), Some(input));
        assert_eq!(net.output_width(), 2);
    }

    #[test]
    fn evaluation_is_bit_deterministic() {
        let layer = Layer::new(
            3,
            2,
            &[f(3, 10), f(-7, 10), f(1, 5), f(-1, 5), f(2, 5), f(9, 10)],
            &[f(1, 8), f(-1, 8)],
            Activation::Tanh,
        )
        .expect("shape is valid");
        let net = Network::new(3, vec![layer]).expect("chain is valid");
        let input = vec![f(1, 3), f(-2, 3), f(5, 4)];
        assert_eq!(net.eval(&input), net.eval(&input));
    }

    #[test]
    fn hash_covers_weights_and_activation() {
        let a = Layer::new(1, 1, &[Fixed::ONE], &[Fixed::ZERO], Activation::Identity)
            .expect("shape is valid");
        let mut b = a.clone();
        assert_eq!(hash_state(&a), hash_state(&b));
        b.weights[0] = Fixed::from_int(2);
        assert_ne!(hash_state(&a), hash_state(&b));
        let c = Layer::new(1, 1, &[Fixed::ONE], &[Fixed::ZERO], Activation::Tanh)
            .expect("shape is valid");
        assert_ne!(hash_state(&a), hash_state(&c));
    }
}
