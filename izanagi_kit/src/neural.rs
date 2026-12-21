//! Deterministic fixed-point feed-forward neural networks.
//!
//! A neural controller cannot join a lockstep simulation while it depends on
//! `f32`/`f64`, platform SIMD intrinsic ordering, or an external runtime. This
//! module is the small inference substrate that can: dense layers evaluated in
//! Q16.16 [`Fixed`], integer-only accumulation, and saturating activation
//! functions. Simulation-time evaluation is inference-only by design: training
//! belongs offline, and trained weights are quantised into `Fixed` before they
//! reach the simulation. Offline neuroevolution can still stay inside the same
//! integer-only boundary through [`mutate_network`] and [`evolve_generation`],
//! which use explicit seeded RNG state rather than floats or wall-clock entropy.
//!
//! Weights are row-major by output neuron: neuron `o` reads
//! `weights[o * inputs + i]`. Dot products accumulate the exact Q32 products
//! in `i128` and round once at the end, rather than rounding every
//! multiplication; the trace remains a pure function of weights and inputs.
//! Offline-trained PyTorch-style `Linear` weights can cross the boundary from
//! SafeTensors F32 bytes through integer-only round-to-nearest-even
//! quantization (`network_from_safetensors`).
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
use crate::rng::SplitMix64;
use crate::safetensors::{self, Safetensors, Tensor};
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

/// Quantize one IEEE-754 binary32 value to Q16.16 without executing any
/// floating-point instructions.
///
/// The conversion is round-to-nearest-even in units of one Q16.16 quantum and
/// saturates finite values outside the representable range. NaN and infinity
/// are rejected as `None`; subnormals are far below one quantum and quantize
/// to zero. This is the deterministic boundary at which offline-trained `f32`
/// weights enter the integer-only simulation.
pub fn fixed_from_f32_bits(bits: u32) -> Option<Fixed> {
    let negative = bits & 0x8000_0000 != 0;
    let exponent = ((bits >> 23) & 0xff) as i32;
    let fraction = u64::from(bits & 0x007f_ffff);
    if exponent == 0xff {
        return None;
    }
    if exponent == 0 {
        return Some(Fixed::ZERO);
    }

    let mantissa = (1_u64 << 23) | fraction;
    // value * 2^16 = mantissa * 2^(exponent - 127 - 23 + 16).
    let shift = exponent - 134;
    let magnitude = if shift >= 8 {
        u64::MAX
    } else if shift >= 0 {
        mantissa << (shift as u32)
    } else {
        shr_round_even(mantissa, (-shift) as u32)
    };

    if negative {
        if magnitude >= 2_147_483_648 {
            Some(Fixed::MIN)
        } else {
            Some(Fixed::from_raw(-(magnitude as i32)))
        }
    } else if magnitude > i32::MAX as u64 {
        Some(Fixed::MAX)
    } else {
        Some(Fixed::from_raw(magnitude as i32))
    }
}

fn shr_round_even(value: u64, shift: u32) -> u64 {
    if shift == 0 {
        return value;
    }
    if shift >= 64 {
        return 0;
    }
    let base = value >> shift;
    let remainder = value & ((1_u64 << shift) - 1);
    let half = 1_u64 << (shift - 1);
    if remainder > half || (remainder == half && base & 1 == 1) {
        base + 1
    } else {
        base
    }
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

fn tensor_element_count(shape: &[u64]) -> Option<usize> {
    let mut count = 1_usize;
    for &dimension in shape {
        count = count.checked_mul(usize::try_from(dimension).ok()?)?;
    }
    Some(count)
}

fn find_tensor<'a>(tensors: &'a [Tensor], name: &str) -> Option<&'a Tensor> {
    tensors.iter().find(|t| t.name == name)
}

fn quantized_tensor(archive: &Safetensors<'_>, tensor: &Tensor) -> Option<Vec<Fixed>> {
    if tensor.dtype != "F32" {
        return None;
    }
    let elements = tensor_element_count(&tensor.shape)?;
    let byte_len = elements.checked_mul(4)?;
    let data = archive.tensor_data(tensor)?;
    if data.len() != byte_len {
        return None;
    }
    let mut out = Vec::with_capacity(elements);
    for bytes in data.chunks_exact(4) {
        out.push(fixed_from_f32_bits(u32::from_le_bytes([
            bytes[0], bytes[1], bytes[2], bytes[3],
        ]))?);
    }
    Some(out)
}

fn layer_from_tensors(
    archive: &Safetensors<'_>,
    tensors: &[Tensor],
    weight_name: &str,
    bias_name: &str,
    activation: Activation,
) -> Option<Layer> {
    let weight = find_tensor(tensors, weight_name)?;
    let bias = find_tensor(tensors, bias_name)?;
    if weight.shape.len() != 2 || bias.shape.len() != 1 || bias.shape[0] != weight.shape[0] {
        return None;
    }
    let outputs = usize::try_from(weight.shape[0]).ok()?;
    let inputs = usize::try_from(weight.shape[1]).ok()?;
    let weights = quantized_tensor(archive, weight)?;
    let biases = quantized_tensor(archive, bias)?;
    Layer::new(inputs, outputs, &weights, &biases, activation)
}

/// Load one dense layer from a SafeTensors archive.
///
/// `weight_name` must name an F32 tensor of shape `[outputs, inputs]` (the
/// PyTorch `Linear` layout) and `bias_name` an F32 tensor of shape
/// `[outputs]`. Values are quantized by [`fixed_from_f32_bits`], so loading
/// the same bytes is bit-identical on every platform. Truncated archives,
/// missing tensors, other dtypes, NaN and infinity are rejected as `None`.
pub fn layer_from_safetensors(
    bytes: &[u8],
    weight_name: &str,
    bias_name: &str,
    activation: Activation,
) -> Option<Layer> {
    let archive = safetensors::parse(bytes)?;
    let tensors = archive.tensors();
    layer_from_tensors(&archive, &tensors, weight_name, bias_name, activation)
}

/// Load a dense feed-forward network from a SafeTensors archive.
///
/// Each entry in `layers` is `(weight tensor name, bias tensor name,
/// activation)` in evaluation order. The input width is inferred from the
/// first weight matrix, adjacent shapes must chain exactly, and an empty layer
/// list is rejected because it would not determine an input width.
pub fn network_from_safetensors(
    bytes: &[u8],
    layers: &[(&str, &str, Activation)],
) -> Option<Network> {
    if layers.is_empty() {
        return None;
    }
    let archive = safetensors::parse(bytes)?;
    let tensors = archive.tensors();
    let mut loaded = Vec::with_capacity(layers.len());
    for &(weight_name, bias_name, activation) in layers {
        loaded.push(layer_from_tensors(
            &archive,
            &tensors,
            weight_name,
            bias_name,
            activation,
        )?);
    }
    let input_width = loaded.first()?.inputs();
    Network::new(input_width, loaded)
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
    active: Vec<std::ops::Range<usize>>,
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
            active: Self::active_ranges(inputs, weights),
            biases: biases.to_vec(),
            activation,
        })
    }

    // A tactile policy often reads only one muscle's block per row. Keep
    // the dense weights authoritative and trim just the outer zero runs.
    fn active_ranges(inputs: usize, weights: &[Fixed]) -> Vec<std::ops::Range<usize>> {
        // For short rows the range lookup can cost more than the dot product.
        if inputs < 8 {
            return Vec::new();
        }
        let rows = weights.chunks_exact(inputs);
        if rows
            .clone()
            .all(|row| row[0] != Fixed::ZERO && row[inputs - 1] != Fixed::ZERO)
        {
            return Vec::new();
        }
        rows.map(|row| {
            let Some(start) = row.iter().position(|&w| w != Fixed::ZERO) else {
                return 0..0;
            };
            let trailing = row.iter().rev().take_while(|&&w| w == Fixed::ZERO).count();
            start..inputs - trailing
        })
        .collect()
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
        for (o, &bias) in self.biases.iter().enumerate() {
            let mut sum = (bias.raw() as i128) << 16;
            let range = self.active.get(o).cloned().unwrap_or(0..self.inputs);
            let base = o * self.inputs;
            let weights = &self.weights[base + range.start..base + range.end];
            for (&w, &x) in weights.iter().zip(&input[range]) {
                sum += w.raw() as i128 * x.raw() as i128;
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

/// Mutate every weight and bias in a network with deterministic integer-only
/// noise.
///
/// Parameters are visited in layer order, then row-major weight order, then
/// bias order. Each value is replaced by a [`SplitMix64::gaussian_fixed`]
/// sample centered on its current value with spread `scale`, using saturating
/// addition at the Q16.16 range boundaries. A non-positive scale is a no-op
/// and consumes no RNG draws. The network architecture and activations are
/// unchanged.
///
/// This is not in-training inference: it is an offline/evolution-time
/// operation whose result is still just a fixed-point [`Network`]. Because the
/// caller supplies the RNG stream explicitly, the mutated network and stream
/// position are pure functions of `(network, seed, draw count, scale)`.
pub fn mutate_network(network: &Network, rng: &mut SplitMix64, scale: Fixed) -> Network {
    let mut mutated = network.clone();
    for layer in &mut mutated.layers {
        for weight in &mut layer.weights {
            let delta = rng.gaussian_fixed(Fixed::ZERO, scale);
            *weight = weight.saturating_add(delta);
        }
        layer.active = Layer::active_ranges(layer.inputs, &layer.weights);
        for bias in &mut layer.biases {
            let delta = rng.gaussian_fixed(Fixed::ZERO, scale);
            *bias = bias.saturating_add(delta);
        }
    }
    mutated
}

/// The selected result of one deterministic `(1 + λ)` evolution generation.
#[derive(Clone, Debug, PartialEq)]
pub struct EvolutionStep {
    /// Network to carry into the next generation: the best mutant when it
    /// strictly improved fitness, otherwise a clone of the previous champion.
    pub network: Network,
    /// Fitness of `network`.
    pub fitness: Fixed,
    /// Whether the champion was replaced by a strictly fitter mutant.
    pub improved: bool,
    /// Best fitness among the mutants evaluated in this generation, even when
    /// it did not beat the champion.
    pub best_mutant_fitness: Fixed,
}

/// Run one deterministic `(1 + λ)` evolution generation over network weights.
///
/// `population` is λ: that many mutants are generated in order by
/// [`mutate_network`], evaluated with `fitness`, and the first strictly best
/// mutant is compared with the champion. Ties keep the earlier mutant, and a
/// mutant equal to the champion does not replace it; both rules prevent
/// hidden drift. Returns `None` for `population == 0`.
///
/// The fitness closure must itself be deterministic for replay-sensitive use:
/// the same network must always receive the same score. It is called exactly
/// `population` times, in mutant generation order. Selection uses only fixed
/// integer comparisons and explicit RNG state, so repeating the same seed,
/// champion, initial champion fitness, scale, population and fitness function
/// reproduces the same generation bit-for-bit.
pub fn evolve_generation<F>(
    rng: &mut SplitMix64,
    champion: &Network,
    champion_fitness: Fixed,
    scale: Fixed,
    population: usize,
    mut fitness: F,
) -> Option<EvolutionStep>
where
    F: FnMut(&Network) -> Fixed,
{
    if population == 0 {
        return None;
    }
    let mut best_mutant: Option<Network> = None;
    let mut best_mutant_fitness = Fixed::MIN;
    for _ in 0..population {
        let mutant = mutate_network(champion, rng, scale);
        let mutant_fitness = fitness(&mutant);
        if best_mutant.is_none() || mutant_fitness > best_mutant_fitness {
            best_mutant = Some(mutant);
            best_mutant_fitness = mutant_fitness;
        }
    }
    let best_mutant = best_mutant?;
    if best_mutant_fitness > champion_fitness {
        Some(EvolutionStep {
            network: best_mutant,
            fitness: best_mutant_fitness,
            improved: true,
            best_mutant_fitness,
        })
    } else {
        Some(EvolutionStep {
            network: champion.clone(),
            fitness: champion_fitness,
            improved: false,
            best_mutant_fitness,
        })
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
    use crate::rng::SplitMix64;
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
    fn local_policy_matches_dense_arithmetic_before_and_after_mutation() {
        let mut weights = [Fixed::ZERO; 3 * 12];
        weights[3] = Fixed::ONE;
        weights[6] = f(-1, 2);
        weights[12] = Fixed::MAX;
        weights[23] = Fixed::MIN;
        let biases = [f(1, 4), Fixed::ZERO, Fixed::ONE];
        let layer =
            Layer::new(12, 3, &weights, &biases, Activation::Identity).expect("valid shape");
        assert_eq!(layer.active, [3..7, 0..12, 0..0]);
        let net = Network::new(12, vec![layer]).expect("valid network");
        let mutated = mutate_network(&net, &mut SplitMix64::new(42), f(1, 4));
        let mut input = [f(1, 3); 12];
        input[3] = f(-5, 4);
        input[11] = Fixed::MIN;
        for network in [net, mutated] {
            let layer = &network.layers()[0];
            let actual = network.eval(&input).expect("matching inputs");
            for (o, row) in layer.weights().chunks_exact(12).enumerate() {
                let mut sum = (layer.biases()[o].raw() as i128) << 16;
                for (w, x) in row.iter().zip(input) {
                    sum += w.raw() as i128 * x.raw() as i128;
                }
                assert_eq!(actual[o], fixed_from_wide(sum));
            }
        }
        let bias_only =
            Layer::new(0, 1, &[], &[Fixed::ONE], Activation::Identity).expect("empty row");
        assert_eq!(bias_only.eval(&[]), Some(vec![Fixed::ONE]));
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

    fn f32_bytes(values: &[f32]) -> Vec<u8> {
        let mut out = Vec::new();
        for &value in values {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }

    fn one_layer_safetensors() -> Vec<u8> {
        let weights = f32_bytes(&[2.0, -1.0, -1.0, 3.0]);
        let biases = f32_bytes(&[0.5, -0.25]);
        let header = r#"{"layer0.weight":{"dtype":"F32","shape":[2,2],"data_offsets":[0,16]},"layer0.bias":{"dtype":"F32","shape":[2],"data_offsets":[16,24]}}"#;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(header.len() as u64).to_le_bytes());
        bytes.extend_from_slice(header.as_bytes());
        bytes.extend_from_slice(&weights);
        bytes.extend_from_slice(&biases);
        bytes
    }

    #[test]
    fn f32_bits_quantize_without_float_execution() {
        assert_eq!(fixed_from_f32_bits(0.0f32.to_bits()), Some(Fixed::ZERO));
        assert_eq!(fixed_from_f32_bits(1.0f32.to_bits()), Some(Fixed::ONE));
        assert_eq!(fixed_from_f32_bits(0.5f32.to_bits()), Some(f(1, 2)));
        assert_eq!(
            fixed_from_f32_bits((-1.0f32).to_bits()),
            Some(Fixed::from_int(-1))
        );
        assert_eq!(fixed_from_f32_bits(f32::MAX.to_bits()), Some(Fixed::MAX));
        assert_eq!(fixed_from_f32_bits((-f32::MAX).to_bits()), Some(Fixed::MIN));
        assert_eq!(fixed_from_f32_bits(1_u32), Some(Fixed::ZERO));
        assert_eq!(fixed_from_f32_bits(f32::NAN.to_bits()), None);
        assert_eq!(fixed_from_f32_bits(f32::INFINITY.to_bits()), None);
        assert_eq!(fixed_from_f32_bits(f32::NEG_INFINITY.to_bits()), None);
    }

    #[test]
    fn f32_quantization_rounds_to_nearest_even() {
        // Half a Q16 quantum above exactly 2.0: the lower neighbor has an even
        // raw mantissa, so the tie rounds down.
        let tie_down = 2.0f32 + f32::from_bits(0x3700_0000);
        assert_eq!(
            fixed_from_f32_bits(tie_down.to_bits()),
            Some(Fixed::from_int(2))
        );
        // One ulp above that tie crosses the midpoint and rounds up one quantum.
        let above_tie = f32::from_bits(tie_down.to_bits() + 1);
        assert_eq!(
            fixed_from_f32_bits(above_tie.to_bits()),
            Some(Fixed::from_int(2) + Fixed::from_raw(1))
        );
    }

    #[test]
    fn safetensors_layer_loads_pytorch_linear_layout() {
        let bytes = one_layer_safetensors();
        let layer =
            layer_from_safetensors(&bytes, "layer0.weight", "layer0.bias", Activation::Identity)
                .expect("fixture layer is valid");
        let manual = Layer::new(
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
        .expect("manual layer is valid");
        assert_eq!(layer, manual);
        assert_eq!(
            layer.eval(&[Fixed::from_int(3), Fixed::from_int(2)]),
            Some(vec![f(9, 2), f(11, 4)])
        );
    }

    #[test]
    fn safetensors_network_infers_input_width_and_hashes_like_manual() {
        let bytes = one_layer_safetensors();
        let loaded = network_from_safetensors(
            &bytes,
            &[("layer0.weight", "layer0.bias", Activation::Identity)],
        )
        .expect("fixture network is valid");
        assert_eq!(loaded.input_width(), 2);
        assert_eq!(loaded.output_width(), 2);
        let manual_layer = Layer::new(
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
        .expect("manual layer is valid");
        let manual = Network::new(2, vec![manual_layer]).expect("manual network is valid");
        assert_eq!(loaded, manual);
        assert_eq!(hash_state(&loaded), hash_state(&manual));
    }

    fn two_layer_safetensors() -> Vec<u8> {
        let header = r#"{"layer0.weight":{"dtype":"F32","shape":[2,2],"data_offsets":[0,16]},"layer0.bias":{"dtype":"F32","shape":[2],"data_offsets":[16,24]},"layer1.weight":{"dtype":"F32","shape":[1,2],"data_offsets":[24,32]},"layer1.bias":{"dtype":"F32","shape":[1],"data_offsets":[32,36]}}"#;
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&(header.len() as u64).to_le_bytes());
        bytes.extend_from_slice(header.as_bytes());
        bytes.extend_from_slice(&f32_bytes(&[2.0, -1.0, -1.0, 3.0]));
        bytes.extend_from_slice(&f32_bytes(&[0.5, -0.25]));
        bytes.extend_from_slice(&f32_bytes(&[0.5, 0.5]));
        bytes.extend_from_slice(&f32_bytes(&[0.0]));
        bytes
    }

    #[test]
    fn safetensors_network_chains_multiple_layers() {
        let bytes = two_layer_safetensors();
        let network = network_from_safetensors(
            &bytes,
            &[
                ("layer0.weight", "layer0.bias", Activation::Identity),
                ("layer1.weight", "layer1.bias", Activation::Identity),
            ],
        )
        .expect("two-layer fixture is valid");
        assert_eq!(network.input_width(), 2);
        assert_eq!(network.output_width(), 1);
        assert_eq!(network.layer_count(), 2);
        assert_eq!(
            network.eval(&[Fixed::from_int(3), Fixed::from_int(2)]),
            Some(vec![f(29, 8)])
        );
    }

    #[test]
    fn safetensors_loader_rejects_bad_shapes_types_and_data() {
        let bytes = one_layer_safetensors();
        assert!(network_from_safetensors(&bytes, &[]).is_none());
        assert!(
            layer_from_safetensors(&bytes, "missing", "layer0.bias", Activation::Identity)
                .is_none()
        );
        assert!(
            layer_from_safetensors(&bytes, "layer0.weight", "missing", Activation::Identity)
                .is_none()
        );
        let mut truncated = bytes.clone();
        truncated.pop();
        assert!(layer_from_safetensors(
            &truncated,
            "layer0.weight",
            "layer0.bias",
            Activation::Identity
        )
        .is_none());

        let wrong_dtype = f32_bytes(&[1.0]);
        let header = br#"{"w":{"dtype":"I32","shape":[1,1],"data_offsets":[0,4]},"b":{"dtype":"F32","shape":[1],"data_offsets":[4,8]}}"#;
        let mut typed = Vec::new();
        typed.extend_from_slice(&(header.len() as u64).to_le_bytes());
        typed.extend_from_slice(header);
        typed.extend_from_slice(&wrong_dtype);
        typed.extend_from_slice(&wrong_dtype);
        assert!(layer_from_safetensors(&typed, "w", "b", Activation::Identity).is_none());
    }

    fn scalar_network() -> Network {
        let layer = Layer::new(1, 1, &[Fixed::ONE], &[Fixed::ZERO], Activation::Identity)
            .expect("scalar layer is valid");
        Network::new(1, vec![layer]).expect("scalar network is valid")
    }

    fn scalar_fitness(network: &Network) -> Fixed {
        network
            .eval(&[Fixed::ONE])
            .expect("scalar network accepts one input")[0]
    }

    fn evolve_scalar(seed: u64) -> (Network, Fixed, usize) {
        let mut rng = SplitMix64::new(seed);
        let mut champion = scalar_network();
        let mut champion_fitness = scalar_fitness(&champion);
        let mut improvements = 0;
        for _ in 0..8 {
            let step = evolve_generation(
                &mut rng,
                &champion,
                champion_fitness,
                f(1, 8),
                6,
                scalar_fitness,
            )
            .expect("non-zero population");
            champion = step.network;
            champion_fitness = step.fitness;
            improvements += usize::from(step.improved);
        }
        (champion, champion_fitness, improvements)
    }

    #[test]
    fn mutation_is_seeded_deterministic_and_shape_preserving() {
        let network = scalar_network();
        let mut rng_a = SplitMix64::new(42);
        let mut rng_b = SplitMix64::new(42);
        let mutated_a = mutate_network(&network, &mut rng_a, f(1, 4));
        let mutated_b = mutate_network(&network, &mut rng_b, f(1, 4));
        assert_eq!(mutated_a, mutated_b);
        assert_eq!(rng_a.state(), rng_b.state());
        assert_ne!(mutated_a, network);
        assert_eq!(mutated_a.input_width(), network.input_width());
        assert_eq!(mutated_a.output_width(), network.output_width());
        assert_eq!(mutated_a.parameter_count(), network.parameter_count());
    }

    #[test]
    fn zero_scale_mutation_is_a_draw_free_noop() {
        let network = scalar_network();
        let mut rng = SplitMix64::new(42);
        let state = rng.state();
        let mutated = mutate_network(&network, &mut rng, Fixed::ZERO);
        assert_eq!(mutated, network);
        assert_eq!(rng.state(), state);
    }

    #[test]
    fn evolution_improves_scalar_fitness_and_replays_bit_identically() {
        let initial = scalar_fitness(&scalar_network());
        let (network_a, fitness_a, improvements_a) = evolve_scalar(7);
        let (network_b, fitness_b, improvements_b) = evolve_scalar(7);
        assert_eq!(network_a, network_b);
        assert_eq!(fitness_a, fitness_b);
        assert_eq!(improvements_a, improvements_b);
        assert_eq!(hash_state(&network_a), hash_state(&network_b));
        assert!(
            improvements_a > 0,
            "seeded search should improve the scalar oracle"
        );
        assert!(
            fitness_a > initial,
            "fitness {fitness_a:?} did not improve over {initial:?}"
        );
    }

    #[test]
    fn equal_fitness_mutant_does_not_replace_champion() {
        let champion = scalar_network();
        let champion_fitness = scalar_fitness(&champion);
        let mut rng = SplitMix64::new(42);
        let step = evolve_generation(
            &mut rng,
            &champion,
            champion_fitness,
            Fixed::ZERO,
            1,
            scalar_fitness,
        )
        .expect("non-zero population");
        assert!(!step.improved);
        assert_eq!(step.network, champion);
        assert_eq!(step.fitness, champion_fitness);
        assert_eq!(step.best_mutant_fitness, champion_fitness);
    }

    #[test]
    fn evolution_rejects_empty_population_without_drawing() {
        let champion = scalar_network();
        let mut rng = SplitMix64::new(42);
        let state = rng.state();
        assert!(evolve_generation(
            &mut rng,
            &champion,
            scalar_fitness(&champion),
            f(1, 8),
            0,
            scalar_fitness,
        )
        .is_none());
        assert_eq!(rng.state(), state);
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
