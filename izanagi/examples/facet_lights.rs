//! Facet Lights — light all nine tiles by flipping crosses on a 3D board.
//! `cargo run -p izanagi --example facet_lights -- --play`
//! Enter one or more commands per line. Without --play, replay a solution.

use izanagi::backend::TerminalBackend;
use izanagi::picking::MeshPicker;
use izanagi::{Color, Engine, Render, Result, Vec3};
use std::collections::VecDeque;
use std::io;

const WIDTH: i32 = 68;
const HEIGHT: i32 = 40;
const CENTER_Y: i32 = HEIGHT / 2 - 2;
const PITCH: f32 = 10.0 * std::f32::consts::SQRT_2;
const SOLUTION: &str = "xwwwwwwxssssssaaaaaaaaaaxddddddddddddddddddddx";

struct Surface {
    tile: usize,
    shade: f32,
    lamp: bool,
}

fn center(tile: usize) -> Vec3 {
    Vec3::new((tile % 3) as f32 - 1.0, 0.0, (tile / 3) as f32 - 1.0) * PITCH
}

// Camera and geometry are fixed. Only the lights and cursor change, so
// keep one visibility map for drawing and input, and drop the mesh.
fn board() -> Result<Vec<Option<Surface>>> {
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    let mut tiles = Vec::new();
    for tile in 0..9 {
        let base = vertices.len();
        for (radius, height) in [(5.5, 0.0), (6.5, -1.5), (6.5, -5.0)] {
            for (x, z) in [
                (-radius, -radius),
                (-radius, radius),
                (radius, radius),
                (radius, -radius),
            ] {
                vertices.push(center(tile) + Vec3::new(x, height, z));
            }
        }
        triangles.extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
        for ring in [base, base + 4] {
            for i in 0..4 {
                let a = ring + i;
                let b = ring + (i + 1) % 4;
                triangles.extend([[a, a + 4, b], [b, a + 4, b + 4]]);
            }
        }
        tiles.resize(triangles.len(), tile);
    }
    let picker = MeshPicker::new(&vertices, &triangles)?;
    let right = (Vec3::X - Vec3::Z).normalize();
    let forward = -Vec3::Y * 0.6 - (Vec3::X + Vec3::Z).normalize() * 0.8;
    let up = right.cross(forward);
    let light = Vec3::new(-0.35, 0.85, 0.4).normalize();
    let mut pixels = Vec::new();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            let origin = right * ((x - WIDTH / 2) as f32 + 0.5)
                + up * ((CENTER_Y - y) as f32 - 0.5)
                - forward * 50.0;
            pixels.push(picker.cast(origin, forward, 100.0).map(|hit| {
                let tile = tiles[hit.triangle];
                let local = hit.position - center(tile);
                Surface {
                    tile,
                    shade: 0.26 + 0.84 * light.dot(hit.normal).max(0.0),
                    lamp: local.x.abs().max(local.z.abs()) < 2.0,
                }
            }));
        }
    }
    Ok(pixels)
}

struct Game {
    cursor: (i32, i32),
    lit: [bool; 9],
    moves: usize,
}

impl Game {
    fn new() -> Self {
        let mut game = Self {
            cursor: (WIDTH / 2, CENTER_Y),
            lit: [true; 9],
            moves: 0,
        };
        for tile in [4, 0, 6, 2] {
            game.flip(tile);
        }
        game
    }

    fn flip(&mut self, tile: usize) {
        for (i, lit) in self.lit.iter_mut().enumerate() {
            if (tile % 3).abs_diff(i % 3) + (tile / 3).abs_diff(i / 3) <= 1 {
                *lit = !*lit;
            }
        }
    }

    fn selected(&self, pixels: &[Option<Surface>]) -> Option<usize> {
        let (x, y) = self.cursor;
        pixels[(y * WIDTH + x) as usize].as_ref().map(|p| p.tile)
    }

    fn step(&mut self, command: char, pixels: &[Option<Surface>]) {
        let (x, y) = self.cursor;
        match command {
            'w' => self.cursor.1 = (y - 2).max(0),
            's' => self.cursor.1 = (y + 2).min(HEIGHT - 2),
            'a' => self.cursor.0 = (x - 2).max(0),
            'd' => self.cursor.0 = (x + 2).min(WIDTH - 2),
            'x' => {
                if let Some(tile) = self.selected(pixels) {
                    self.flip(tile);
                    self.moves += 1;
                }
            }
            'r' => *self = Self::new(),
            _ => {}
        }
    }

    fn draw(&self, pixels: &[Option<Surface>], render: &mut Render) {
        let selected = self.selected(pixels);
        for (i, pixel) in pixels.iter().enumerate() {
            let Some(p) = pixel else { continue };
            let mut color = match (self.lit[p.tile], p.lamp) {
                (true, true) => Color::rgb8(235, 255, 219),
                (true, false) => Color::rgb8(39, 221, 184),
                (false, true) => Color::rgb8(26, 22, 57),
                (false, false) => Color::rgb8(103, 94, 168),
            };
            if selected == Some(p.tile) && !p.lamp {
                color = color.lerp(Color::rgb8(255, 193, 47), 0.68);
            }
            let (x, y) = (i as i32 % WIDTH, i as i32 / WIDTH);
            render.rect(x as f32, y as f32, 1.0, 1.0, (color * p.shade).with_alpha(1.0));
        }
        let (x, y) = (self.cursor.0 as f32, self.cursor.1 as f32);
        render.rect(x - 2.0, y, 5.0, 1.0, Color::WHITE);
        render.rect(x, y - 2.0, 1.0, 5.0, Color::WHITE);
        render.rect(x, y, 1.0, 1.0, Color::BLACK);
        let count = self.lit.iter().filter(|&&on| on).count();
        render.text(
            0.0,
            HEIGHT as f32,
            1.0,
            Color::WHITE,
            format!("FACET LIGHTS   {count}/9 lit   {} moves   Light all nine tiles", self.moves),
        );
        render.text(
            0.0,
            HEIGHT as f32,
            1.0,
            Color::WHITE,
            "WASD move   X flip tile + neighbors   R reset   Q quit   + Enter",
        );
    }
}

fn main() -> Result<()> {
    let play = std::env::args().any(|arg| arg == "--play");
    let terminal = play || std::env::args().any(|arg| arg == "--terminal");
    let mut engine = if terminal {
        let backend = TerminalBackend::new()
            .no_quit()
            .size(WIDTH as u32, HEIGHT as u32 / 2)
            .canvas(WIDTH as f32, HEIGHT as f32);
        Engine::with_backend(Box::new(backend))
    } else {
        Engine::new()
    };
    engine.render.resize(WIDTH as u32, HEIGHT as u32);
    engine.render.set_clear(Color::rgb8(13, 16, 39));
    let pixels = board()?;
    let mut game = Game::new();
    let mut commands = VecDeque::new();
    if !play {
        commands.extend(SOLUTION.chars());
    }
    engine.run(|e| {
        if e.frame() > 0 {
            if play && commands.is_empty() {
                let mut line = String::new();
                if !matches!(io::stdin().read_line(&mut line), Ok(n) if n > 0) {
                    e.quit();
                    return;
                }
                commands.extend(line.trim().chars().map(|c| c.to_ascii_lowercase()));
            }
            match commands.pop_front() {
                Some('q') => e.quit(),
                Some(key) => game.step(key, &pixels),
                None if !play => e.quit(),
                None => {}
            }
        }
        game.draw(&pixels, &mut e.render);
        if game.lit == [true; 9] {
            e.quit();
        }
    })?;
    let won = game.lit == [true; 9];
    if !play {
        assert!(won);
        assert_eq!(game.moves, 4);
    }
    println!("Facet Lights — {} in {} moves", if won { "solved" } else { "quit" }, game.moves);
    Ok(())
}
