//! Inspect a mesh in a truecolor terminal, or print one frame headlessly.
//! `cargo run -p izanagi_kit --example obj_viewer -- --play [model.obj]`
//! A/D rotate, W/S tilt, +/- zoom, M cycles material, wire and UV views,
//! R resets and Q exits. Press Enter after one or more commands.
//! Materials use a preview palette. UV mode shows a procedural checker,
//! with gray for triangles missing texture coordinates.

use izanagi_kit::content::Color;
use izanagi_kit::obj::{load_mesh, IndexedMesh};
use izanagi_kit::poly::orient;
use izanagi_kit::quat::Quat;
use izanagi_kit::raster::line;
use izanagi_kit::{Fixed, Screen, Vec3};
use std::collections::BTreeMap;
use std::io::{self, Write};

const W: i32 = 72;
const H: i32 = 42;
const SUB: i32 = 16;
const BG: Color = Color::rgb(12, 19, 37);
const PALETTE: [Color; 6] = [
    Color::rgb(75, 234, 204),
    Color::rgb(105, 138, 204),
    Color::rgb(255, 208, 109),
    Color::rgb(255, 123, 65),
    Color::rgb(197, 147, 255),
    Color::rgb(166, 217, 107),
];

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Material,
    Wire,
    Uv,
}

struct View {
    yaw: i32,
    pitch: i32,
    zoom: i32,
    mode: Mode,
}

impl Default for View {
    fn default() -> Self {
        Self {
            yaw: 34,
            pitch: 2,
            zoom: 100,
            mode: Mode::Material,
        }
    }
}

impl View {
    fn input(&mut self, command: char) -> bool {
        match command.to_ascii_lowercase() {
            'a' => self.yaw = (self.yaw - 1).rem_euclid(36),
            'd' => self.yaw = (self.yaw + 1).rem_euclid(36),
            'w' => self.pitch = (self.pitch + 1).rem_euclid(36),
            's' => self.pitch = (self.pitch - 1).rem_euclid(36),
            '+' => self.zoom = (self.zoom + 20).min(400),
            '-' => self.zoom = (self.zoom - 20).max(20),
            'm' => {
                self.mode = match self.mode {
                    Mode::Material => Mode::Wire,
                    Mode::Wire => Mode::Uv,
                    Mode::Uv => Mode::Material,
                }
            }
            'r' => *self = Self::default(),
            'q' => return false,
            _ => {}
        }
        true
    }

    fn rotation(&self) -> Quat {
        let angle = |steps| Fixed::PI.mul(Fixed::from_ratio(steps, 18));
        let x = Vec3::new(Fixed::ONE, Fixed::ZERO, Fixed::ZERO);
        let y = Vec3::new(Fixed::ZERO, Fixed::ONE, Fixed::ZERO);
        let pitch = Quat::from_axis_angle(x, angle(self.pitch)).unwrap();
        let yaw = Quat::from_axis_angle(y, angle(self.yaw)).unwrap();
        pitch.mul(yaw)
    }
}

// Center the referenced vertices and fit their bounding sphere. Widen
// before subtracting so models spanning the full fixed range also fit.
fn fit(mesh: &IndexedMesh) -> Vec<Vec3> {
    let mut lo = [i64::MAX; 3];
    let mut hi = [i64::MIN; 3];
    for v in &mesh.vertices {
        for (i, p) in v.position.iter().enumerate() {
            lo[i] = lo[i].min(i64::from(p.raw()));
            hi[i] = hi[i].max(i64::from(p.raw()));
        }
    }
    let span = (0..3).map(|i| hi[i] - lo[i]).max().unwrap();
    let mut points = Vec::with_capacity(mesh.vertices.len());
    let mut radius = Fixed::ZERO;
    for vertex in &mesh.vertices {
        let axis = |i: usize| {
            let offset = 2 * i64::from(vertex.position[i].raw()) - lo[i] - hi[i];
            Fixed::from_raw((offset * 65536 / span) as i32)
        };
        let p = Vec3::new(axis(0), axis(1), axis(2));
        radius = radius.max(p.len());
        points.push(p);
    }
    let scale = radius.recip();
    for p in &mut points {
        *p = p.scale(scale);
    }
    points
}

#[derive(Clone, Copy)]
struct Projected {
    pos: Vec3,
    xy: (i32, i32),
    uv: Option<[Fixed; 2]>,
    normal: Option<Vec3>,
}

struct Frame {
    pixels: Vec<Color>,
    depth: Vec<i32>,
}

impl Frame {
    fn wire(&mut self, vertices: [Projected; 3], color: Color) {
        let [a, b, c] = vertices.map(|v| (v.xy.0.div_euclid(SUB), v.xy.1.div_euclid(SUB)));
        for (start, end) in [(a, b), (b, c), (c, a)] {
            for (x, y) in line(start, end) {
                if (0..W).contains(&x) && (0..H).contains(&y) {
                    self.pixels[(y * W + x) as usize] = color;
                }
            }
        }
    }

    fn fill(&mut self, vertices: [Projected; 3], color: Color, mode: Mode) {
        let [a, b, c] = vertices.map(|p| p.xy);
        // Fitted radius <= 1, maximum zoom 4x. Projected edge deltas
        // stay below 3000 subpixels, so even a full-range UV times a
        // barycentric weight fits comfortably in i64.
        let area = orient(a, b, c) as i64;
        if area == 0 {
            return;
        }
        let bounds = |a: i32, b: i32, c: i32, size: i32| {
            (a.min(b).min(c) / SUB).max(0)..=(a.max(b).max(c) / SUB).min(size - 1)
        };
        let [p, q, r] = vertices.map(|v| v.pos);
        let normal = (q - p).cross(r - p).normalize().unwrap_or(Vec3::ZERO);
        let light = Vec3::new(
            Fixed::from_ratio(-3, 10),
            Fixed::from_ratio(6, 10),
            Fixed::from_ratio(7, 10),
        );
        let brightness = vertices.map(|v| {
            let dot = v.normal.unwrap_or(normal).dot(light).clamp01();
            90 + dot.mul(Fixed::from_int(165)).to_int_round()
        });
        let xs = bounds(a.0, b.0, c.0, W);
        let ys = bounds(a.1, b.1, c.1, H);
        if xs.is_empty() || ys.is_empty() {
            return;
        }
        // Edge functions are affine. Evaluate once at the first pixel
        // center, then step by exact differences across rows and columns.
        let sample = (xs.start() * SUB + SUB / 2, ys.start() * SUB + SUB / 2);
        let edges = [(b, c), (c, a), (a, b)];
        let sign = area.signum();
        let area = area.abs();
        let mut row = edges.map(|(p, q)| orient(p, q, sample) as i64 * sign);
        let dx = edges.map(|(p, q)| i64::from((p.1 - q.1) * SUB) * sign);
        let dy = edges.map(|(p, q)| i64::from((q.0 - p.0) * SUB) * sign);
        for y in ys {
            let mut current = row;
            for x in xs.clone() {
                let weights = current;
                for i in 0..3 {
                    current[i] += dx[i];
                }
                if weights.iter().any(|&w| w < 0) {
                    continue;
                }
                // Orthographic projection makes depth, lighting and UVs
                // linear in the same screen-space barycentric coordinates.
                let interpolate = |values: [i32; 3]| {
                    let sum: i64 = weights
                        .iter()
                        .zip(values)
                        .map(|(w, v)| w * i64::from(v))
                        .sum();
                    (sum / area) as i32
                };
                let depth = interpolate(vertices.map(|v| v.pos.z.raw()));
                let index = (y * W + x) as usize;
                if depth <= self.depth[index] {
                    continue;
                }
                self.depth[index] = depth;
                self.pixels[index] = if mode == Mode::Uv {
                    if let [Some(a), Some(b), Some(c)] = vertices.map(|v| v.uv) {
                        let tile = |i: usize| {
                            interpolate([a[i].raw(), b[i].raw(), c[i].raw()]).div_euclid(8192)
                        };
                        if (tile(0) + tile(1)) % 2 == 0 {
                            PALETTE[0]
                        } else {
                            PALETTE[1]
                        }
                    } else {
                        Color::rgb(87, 95, 113)
                    }
                } else {
                    let shade = interpolate(brightness);
                    let channel = |v: u8| (i32::from(v) * shade / 255) as u8;
                    Color::rgb(channel(color.r), channel(color.g), channel(color.b))
                };
            }
            for i in 0..3 {
                row[i] += dy[i];
            }
        }
    }

    fn ansi(&self) -> String {
        let mut screen = Screen::new(W as u32, H as u32 / 2);
        for y in 0..H / 2 {
            for x in 0..W {
                let i = (2 * y * W + x) as usize;
                screen.set(x, y, '▀', self.pixels[i], self.pixels[i + W as usize]);
            }
        }
        screen.to_ansi()
    }
}

fn render(mesh: &IndexedMesh, points: &[Vec3], view: &View) -> Frame {
    let rotation = view.rotation();
    let scale = Fixed::from_ratio((H / 2 - 1) * SUB * view.zoom, 100);
    let vertices: Vec<_> = mesh
        .vertices
        .iter()
        .zip(points)
        .map(|(v, &p)| {
            let pos = rotation.rotate(p);
            let x = W * SUB / 2 + pos.x.mul(scale).to_int_round();
            let y = H * SUB / 2 - pos.y.mul(scale).to_int_round();
            let normal = v
                .normal
                .and_then(|[x, y, z]| Vec3::new(x, y, z).normalize())
                .map(|n| rotation.rotate(n));
            Projected {
                pos,
                xy: (x, y),
                uv: v.uv,
                normal,
            }
        })
        .collect();
    let mut frame = Frame {
        pixels: vec![BG; (W * H) as usize],
        depth: vec![i32::MIN; (W * H) as usize],
    };
    let mut colors = BTreeMap::new();
    for part in &mesh.parts {
        let next = PALETTE[colors.len() % PALETTE.len()];
        let color = *colors.entry(&part.material).or_insert(next);
        for &triangle in &mesh.triangles[part.triangles.clone()] {
            let projected = triangle.map(|i| vertices[i]);
            if view.mode == Mode::Wire {
                frame.wire(projected, color);
            } else {
                frame.fill(projected, color, view.mode);
            }
        }
    }
    frame
}

fn run() -> Result<(), String> {
    let mut play = false;
    let mut path = None;
    for arg in std::env::args_os().skip(1) {
        if arg == "--play" {
            play = true;
        } else if arg == "--help" || arg == "-h" {
            println!("Usage: obj_viewer [--play] [model.obj]");
            return Ok(());
        } else if path.replace(std::path::PathBuf::from(arg)).is_some() {
            return Err("expected a single OBJ path".into());
        }
    }
    let source = match &path {
        Some(file) => {
            std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?
        }
        None => include_str!("arch.obj").to_owned(),
    };
    let mesh = load_mesh(&source).map_err(|e| e.to_string())?;
    if mesh.triangles.is_empty() {
        return Err("OBJ has no faces to display".into());
    }
    let points = fit(&mesh);
    let mut view = View::default();
    if play {
        print!("\x1b[2J");
    }
    loop {
        let frame = render(&mesh, &points, &view);
        if path.is_none() && !play {
            assert_eq!(mesh.triangles.len(), 88);
            assert_eq!(mesh.parts.len(), 5);
            assert!(frame.pixels.iter().any(|p| p.g > 150));
            assert!(frame.pixels.iter().any(|p| p.r > 150 && p.b < 80));
        }
        let mode = match view.mode {
            Mode::Material => "Material",
            Mode::Wire => "Wire",
            Mode::Uv => "UV checker",
        };
        println!("{}", frame.ansi());
        println!(
            "{mode}   {} vertices   {} triangles   {} parts   {}%\x1b[K",
            mesh.vertices.len(),
            mesh.triangles.len(),
            mesh.parts.len(),
            view.zoom
        );
        if !play {
            break;
        }
        print!("A/D turn  W/S tilt  +/- zoom  M mode  R reset  Q quit  + Enter\x1b[K\n> \x1b[K");
        io::stdout().flush().map_err(|e| e.to_string())?;
        let mut input = String::new();
        if io::stdin()
            .read_line(&mut input)
            .map_err(|e| e.to_string())?
            == 0
            || !input.chars().all(|c| view.input(c))
        {
            break;
        }
    }
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[test]
fn depth_wins_in_both_draw_orders() {
    let mut mesh = load_mesh(
        "v -1 -1 1\nv 1 -1 1\nv 0 1 1\nv -1 -1 -1\nv 1 -1 -1\nv 0 1 -1\n\
             f 1 2 3\nf 4 5 6",
    )
    .unwrap();
    let points = fit(&mesh);
    let view = View {
        yaw: 0,
        pitch: 0,
        ..View::default()
    };
    let center = ((H / 2) * W + W / 2) as usize;
    let first = render(&mesh, &points, &view);
    assert!(first.depth[center] > 0);
    mesh.triangles.reverse();
    assert_eq!(first.depth, render(&mesh, &points, &view).depth);
}

#[test]
fn full_orbit_and_reset_reproduce_the_initial_frame() {
    let mesh = load_mesh(include_str!("arch.obj")).unwrap();
    let points = fit(&mesh);
    let mut view = View::default();
    let initial = render(&mesh, &points, &view).pixels;
    for key in ['d', 's'] {
        for _ in 0..36 {
            view.input(key);
        }
        assert_eq!(initial, render(&mesh, &points, &view).pixels);
    }
    for key in ['a', '+', 'm', 'm'] {
        view.input(key);
        assert_ne!(initial, render(&mesh, &points, &view).pixels);
    }
    view.input('r');
    assert_eq!(initial, render(&mesh, &points, &view).pixels);
}
