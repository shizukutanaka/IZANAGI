//! Lumen Vault — collect the two suns and enter the gate.
//! Run with --play for keyboard input, --terminal for an animated solution,
//! or no arguments for the same replay without a display.

use izanagi::backend::TerminalBackend;
use izanagi::render3d::{Texture3d, UvMesh3d};
use izanagi::{Camera3d, Color, Engine, Mesh3d, Render, Render3d, Result, Transform3d, Vec2, Vec3};
use std::collections::VecDeque;
use std::f32::consts::FRAC_PI_2;
use std::io;

const WIDTH: u32 = 88;
const HEIGHT: u32 = 48;
const STEP: u64 = 8;
const REPLAY: &str = "wwwwdwwdwwawwwwdwddwww";
const MAP: [[u8; 9]; 7] = [
    *b"#########",
    *b"#...#..E#",
    *b"#.#.#.#.#",
    *b"#*#.....#",
    *b"#.###.#*#",
    *b"#.....#.#",
    *b"#########",
];
const DIRECTIONS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

#[derive(Clone, Copy)]
struct Pose {
    x: i32,
    z: i32,
    facing: usize,
}

impl Pose {
    fn eye(self) -> Vec3 {
        Vec3::new(self.x as f32, 0.45, self.z as f32)
    }

    fn camera(self, next: Self, t: f32) -> Result<Camera3d> {
        let eye = self.eye().lerp(next.eye(), t);
        let turn = match (next.facing + 4 - self.facing) % 4 {
            3 => -1.0,
            n => n as f32,
        };
        let yaw = (self.facing as f32 + t * turn) * FRAC_PI_2;
        let forward = Vec3::new(yaw.sin(), 0.0, -yaw.cos());
        Camera3d::look_at(eye, eye + forward, Vec3::Y, 1.28, 0.045)
    }
}

struct Vault {
    map: [[u8; 9]; 7],
    player: Pose,
    suns: u8,
}

impl Vault {
    fn new() -> Self {
        Self {
            map: MAP,
            player: Pose {
                x: 1,
                z: 5,
                facing: 0,
            },
            suns: 0,
        }
    }

    fn escaped(&self) -> bool {
        self.map[self.player.z as usize][self.player.x as usize] == b'E'
    }

    fn step(&mut self, key: char) {
        let facing = self.player.facing;
        match key {
            'a' => self.player.facing = (facing + 3) % 4,
            'd' => self.player.facing = (facing + 1) % 4,
            'r' => *self = Self::new(),
            'w' | 's' => {
                let (dx, dz) = DIRECTIONS[facing];
                let sign = if key == 'w' { 1 } else { -1 };
                let x = self.player.x + sign * dx;
                let z = self.player.z + sign * dz;
                // The outside ring is solid, so a move never leaves the map.
                let tile = &mut self.map[z as usize][x as usize];
                if *tile == b'#' || (*tile == b'E' && self.suns < 2) {
                    return;
                }
                if *tile == b'*' {
                    self.suns += 1;
                    *tile = b'.';
                }
                self.player = Pose { x, z, facing };
            }
            _ => {}
        }
    }

    fn hud(&self, render: &mut Render) {
        let gold = Color::rgb8(255, 193, 59);
        let mint = Color::rgb8(60, 247, 208);
        render.rect(1.0, 1.0, 20.0, 16.0, Color::rgb8(11, 9, 32));
        for (z, row) in self.map.iter().enumerate() {
            for (x, &tile) in row.iter().enumerate() {
                let color = match tile {
                    b'#' => Color::rgb8(76, 72, 123),
                    b'*' => gold,
                    b'E' => mint,
                    _ => continue,
                };
                render.rect(2.0 + x as f32 * 2.0, 2.0 + z as f32 * 2.0, 2.0, 2.0, color);
            }
        }
        let (dx, dz) = DIRECTIONS[self.player.facing];
        let x = 2.0 + self.player.x as f32 * 2.0;
        let y = 2.0 + self.player.z as f32 * 2.0;
        render.rect(x, y, 2.0, 2.0, Color::WHITE);
        render.rect(x + dx as f32, y + dz as f32, 2.0, 2.0, Color::rgb8(254, 89, 121));
        let goal = match self.suns {
            _ if self.escaped() => "Escaped!",
            2 => "Reach the mint gate",
            _ => "Collect both gold suns",
        };
        let heading = ["North", "East", "South", "West"][self.player.facing];
        render.text(
            0.0,
            HEIGHT as f32,
            1.0,
            gold,
            format!("LUMEN VAULT    Suns {}/2    {heading}    {goal}", self.suns),
        );
        render.text(
            0.0,
            HEIGHT as f32,
            1.0,
            Color::WHITE,
            "W/S move    A/D turn    R restart    Q quit    Enter to confirm",
        );
    }
}

// Generate the palette and tile art once, before the first frame.
fn tile(mut paint: impl FnMut(usize, usize) -> [u8; 3]) -> Result<Texture3d> {
    let mut pixels = Vec::with_capacity(256);
    for y in 0..16 {
        for x in 0..16 {
            pixels.push(paint(x, y));
        }
    }
    Texture3d::new(16, 16, pixels)
}

struct Tiles {
    floor: Texture3d,
    wall: Texture3d,
    gate: Texture3d,
}

impl Tiles {
    fn new() -> Result<Self> {
        let floor = tile(|x, y| {
            let edge = x.min(15 - x).min(y.min(15 - y));
            match edge {
                0 => [21, 17, 46],
                1 => [75, 68, 118],
                _ if x.abs_diff(8) + y.abs_diff(8) == 4 => [122, 103, 158],
                _ => [51, 45, 88],
            }
        })?;
        let wall = tile(|x, y| {
            let joint = (x + 4 * (y / 4)) % 8;
            match y {
                0 | 14 => [65, 216, 197],
                1 | 13 | 15 => [23, 38, 71],
                _ if joint == 0 || y % 4 == 0 => [38, 35, 73],
                _ if y % 4 == 1 => [114, 102, 160],
                _ if joint == 1 => [98, 92, 151],
                _ => [78, 73, 128],
            }
        })?;
        let gate = tile(|x, y| {
            let dx = x.abs_diff(8);
            let arch = dx.max(6usize.saturating_sub(y) + dx / 2);
            match arch {
                0..=4 if dx + y.abs_diff(8) <= 2 => [240, 255, 200],
                0..=4 => [16, 112, 120],
                5 => [79, 255, 198],
                _ => [30, 26, 68],
            }
        })?;
        Ok(Self { floor, wall, gate })
    }

    // Reuse one quad for the floor and each exposed side of a wall.
    fn layout(&self) -> Vec<(Transform3d, &Texture3d)> {
        let mut surfaces = Vec::new();
        for (z, row) in MAP.iter().enumerate() {
            for (x, &cell) in row.iter().enumerate() {
                if cell == b'#' {
                    continue;
                }
                let center = Vec3::new(x as f32, 0.0, z as f32);
                surfaces.push((
                    Transform3d {
                        translation: center,
                        rotation: Vec3::X * -FRAC_PI_2,
                        ..Default::default()
                    },
                    &self.floor,
                ));
                for (side, (dx, dz)) in DIRECTIONS.into_iter().enumerate() {
                    let neighbor = MAP[(z as i32 + dz) as usize][(x as i32 + dx) as usize];
                    if neighbor == b'#' {
                        let texture = if cell == b'E' && side == 0 {
                            &self.gate
                        } else {
                            &self.wall
                        };
                        surfaces.push((
                            Transform3d {
                                translation: center + Vec3::new(dx as f32, 1.0, dz as f32) * 0.5,
                                rotation: Vec3::Y * (-(side as f32) * FRAC_PI_2),
                                ..Default::default()
                            },
                            texture,
                        ));
                    }
                }
            }
        }
        surfaces
    }
}

fn main() -> Result<()> {
    let play = std::env::args().any(|s| s == "--play");
    let mut engine = if play || std::env::args().any(|s| s == "--terminal") {
        let terminal = TerminalBackend::new()
            .size(WIDTH, HEIGHT / 2)
            .canvas(WIDTH as f32, HEIGHT as f32)
            .no_quit();
        Engine::with_backend(Box::new(terminal))
    } else {
        Engine::new()
    };
    engine.render.resize(WIDTH, HEIGHT);
    engine.render.set_clear(Color::rgb8(43, 29, 86));
    let quad = Mesh3d::new(
        vec![
            Vec3::new(-0.5, 0.5, 0.0),
            Vec3::new(-0.5, -0.5, 0.0),
            Vec3::new(0.5, -0.5, 0.0),
            Vec3::new(0.5, 0.5, 0.0),
        ],
        vec![[0, 1, 2], [0, 2, 3]],
    )?;
    let corner = Vec2::new(1.0, 1.0);
    let uvs = [[Vec2::ZERO, Vec2::Y, corner], [Vec2::ZERO, corner, Vec2::X]];
    let panel = UvMesh3d::new(&quad, &uvs)?;
    let tiles = Tiles::new()?;
    let surfaces = tiles.layout();
    let sun = Mesh3d::cube();
    let sky: Vec<_> = (0..HEIGHT / 2)
        .map(|y| {
            Color::rgb8(44, 28, 98).lerp(Color::rgb8(255, 135, 119), y as f32 / (HEIGHT / 2) as f32)
        })
        .collect();
    let mut game = Vault::new();
    let mut previous = game.player;
    let mut view = Render3d::new(WIDTH, HEIGHT, previous.camera(previous, 0.0)?)?;
    let mut commands = VecDeque::new();
    if !play {
        commands.extend(REPLAY.chars());
    }
    engine.run(|e| {
        let phase = e.frame() % STEP;
        if e.frame() > 0 && phase == 0 {
            if play && commands.is_empty() {
                let mut line = String::new();
                if !matches!(io::stdin().read_line(&mut line), Ok(n) if n > 0) {
                    e.quit();
                    return;
                }
                commands.extend(
                    line.split_whitespace()
                        .flat_map(str::chars)
                        .map(|c| c.to_ascii_lowercase()),
                );
            }
            previous = game.player;
            match commands.pop_front() {
                Some('q') => e.quit(),
                Some(key) => {
                    game.step(key);
                    if key == 'r' {
                        previous = game.player;
                    }
                }
                None if !play => e.quit(),
                None => {}
            }
        }
        let t = (phase + 1) as f32 / STEP as f32;
        view.camera = previous
            .camera(game.player, t * t * (3.0 - 2.0 * t))
            .expect("valid maze pose");
        view.clear();
        for (pose, texture) in &surfaces {
            view.draw_textured(&panel, *pose, texture);
        }
        let time = e.frame() as f32 * 0.08;
        view.light_direction = Vec3::new(-0.4, 0.8, 0.6);
        for (z, row) in game.map.iter().enumerate() {
            for (x, &cell) in row.iter().enumerate() {
                if cell == b'*' {
                    let pose = Transform3d {
                        translation: Vec3::new(x as f32, 0.46 + 0.05 * time.sin(), z as f32),
                        rotation: Vec3::new(time, 0.6, 0.78),
                        scale: Vec3::new(0.32, 0.32, 0.32),
                    };
                    view.draw_mesh(&sun, pose, Color::rgb8(255, 192, 43));
                }
            }
        }
        view.light_direction = Vec3::ZERO;
        for (y, &color) in sky.iter().enumerate() {
            e.render.rect(0.0, y as f32, WIDTH as f32, 1.0, color);
        }
        view.blit(&mut e.render, 0.0, 0.0);
        game.hud(&mut e.render);
        if game.escaped() && phase == STEP - 1 {
            e.quit();
        }
    })?;
    if !play {
        assert!(game.escaped() && game.suns == 2);
    }
    println!(
        "Lumen Vault — {} with {}/2 suns",
        if game.escaped() { "escaped" } else { "quit" },
        game.suns
    );
    Ok(())
}
