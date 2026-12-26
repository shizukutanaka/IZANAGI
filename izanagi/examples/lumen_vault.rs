//! Lumen Vault — collect the two suns and enter the gate when it glows mint.
//! Run with --play for keyboard input, --terminal for an animated solution,
//! or no arguments for the same replay without a display.
//! In play mode, H toggles a shortest path to the nearest remaining sun,
//! then to the exit. Restarting turns the guide off.

use izanagi::backend::TerminalBackend;
use izanagi::render3d::{StaticBatch3d, Texture3d, UvMesh3d};
use izanagi::tilemap::{FlowField, Tilemap};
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
    *b"#..+#..E#",
    *b"#.#.#.#.#",
    *b"#*#..+..#",
    *b"#+###.#*#",
    *b"#.+..+#+#",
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
    player: Pose,
    // A collected sun has no position to render or pick up again.
    suns: Vec<Option<(i32, i32)>>,
    guide: Option<FlowField>,
}

impl Vault {
    fn new() -> Self {
        let mut suns = Vec::new();
        for (z, row) in MAP.iter().enumerate() {
            for (x, &tile) in row.iter().enumerate() {
                if tile == b'*' {
                    suns.push(Some((x as i32, z as i32)));
                }
            }
        }
        Self {
            player: Pose {
                x: 1,
                z: 5,
                facing: 0,
            },
            suns,
            guide: None,
        }
    }

    fn collected(&self) -> usize {
        self.suns.iter().filter(|sun| sun.is_none()).count()
    }

    fn gate_open(&self) -> bool {
        self.suns.iter().all(Option::is_none)
    }

    fn gate_color(&self) -> Color {
        if self.gate_open() {
            Color::rgb8(34, 247, 184)
        } else {
            Color::rgb8(255, 54, 74)
        }
    }

    fn escaped(&self) -> bool {
        MAP[self.player.z as usize][self.player.x as usize] == b'E'
    }

    fn can_enter(&self, tile: u8) -> bool {
        tile != b'#' && (tile != b'E' || self.gate_open())
    }

    // Turning and walking reuse the same routes until a pickup changes the goals.
    fn routes(&self) -> FlowField {
        let mut map = Tilemap::new(MAP[0].len() as u32, MAP.len() as u32, 1.0);
        let mut goals: Vec<_> = self.suns.iter().flatten().copied().collect();
        for (z, row) in MAP.iter().enumerate() {
            for (x, &tile) in row.iter().enumerate() {
                if !self.can_enter(tile) {
                    map.set(x as i32, z as i32, 1);
                } else if tile == b'E' {
                    goals.push((x as i32, z as i32));
                }
            }
        }
        map.flow_field(&goals)
    }

    fn path(&self) -> impl Iterator<Item = (i32, i32)> + '_ {
        self.guide
            .iter()
            .flat_map(|field| field.path_from(self.player.x, self.player.z))
    }

    // Face the next tile even on a U-turn so the player sees the destination.
    fn hint(&self) -> Option<&'static str> {
        let (x, z) = self.path().nth(1)?;
        let step = (x - self.player.x, z - self.player.z);
        let heading = DIRECTIONS.iter().position(|&dir| dir == step)?;
        Some(match (heading + 4 - self.player.facing) % 4 {
            0 => "W forward",
            3 => "A turn left",
            _ => "D turn right",
        })
    }

    fn step(&mut self, key: char) {
        let facing = self.player.facing;
        match key {
            'a' => self.player.facing = (facing + 3) % 4,
            'd' => self.player.facing = (facing + 1) % 4,
            'r' => *self = Self::new(),
            'h' => self.guide = self.guide.is_none().then(|| self.routes()),
            'w' | 's' => {
                let (dx, dz) = DIRECTIONS[facing];
                let sign = if key == 'w' { 1 } else { -1 };
                let x = self.player.x + sign * dx;
                let z = self.player.z + sign * dz;
                // The outside ring is solid, so a move never leaves the map.
                let tile = MAP[z as usize][x as usize];
                if !self.can_enter(tile) {
                    return;
                }
                if let Some(sun) = self.suns.iter_mut().find(|sun| **sun == Some((x, z))) {
                    *sun = None;
                    if self.guide.is_some() {
                        self.guide = Some(self.routes());
                    }
                }
                self.player = Pose { x, z, facing };
            }
            _ => {}
        }
    }

    fn hud(&self, render: &mut Render) {
        let gold = Color::rgb8(255, 193, 59);
        render.rect(1.0, 1.0, 20.0, 16.0, Color::rgb8(11, 9, 32));
        for (x, z) in self.path() {
            render.rect(
                2.0 + x as f32 * 2.0,
                2.0 + z as f32 * 2.0,
                2.0,
                2.0,
                Color::rgb8(78, 255, 203),
            );
        }
        for (z, row) in MAP.iter().enumerate() {
            for (x, &tile) in row.iter().enumerate() {
                let color = match tile {
                    b'#' => Color::rgb8(76, 72, 123),
                    b'E' => self.gate_color(),
                    _ => continue,
                };
                render.rect(2.0 + x as f32 * 2.0, 2.0 + z as f32 * 2.0, 2.0, 2.0, color);
            }
        }
        for &(x, z) in self.suns.iter().flatten() {
            render.rect(2.0 + x as f32 * 2.0, 2.0 + z as f32 * 2.0, 2.0, 2.0, gold);
        }
        let (dx, dz) = DIRECTIONS[self.player.facing];
        let x = 2.0 + self.player.x as f32 * 2.0;
        let y = 2.0 + self.player.z as f32 * 2.0;
        render.rect(x, y, 2.0, 2.0, Color::WHITE);
        render.rect(x + dx as f32, y + dz as f32, 2.0, 2.0, Color::rgb8(254, 89, 121));
        let collected = self.collected();
        let goal = if self.escaped() {
            "Escaped!"
        } else if self.gate_open() {
            "Reach the mint gate"
        } else {
            "Collect both gold suns"
        };
        let heading = ["North", "East", "South", "West"][self.player.facing];
        let mut status =
            format!("LUMEN VAULT    Suns {collected}/{}    {heading}    {goal}", self.suns.len());
        if let Some(hint) = self.hint() {
            status.push_str("    ");
            status.push_str(hint);
        }
        render.text(0.0, HEIGHT as f32, 1.0, gold, status);
        render.text(
            0.0,
            HEIGHT as f32,
            1.0,
            Color::WHITE,
            "W/S move    A/D turn    H guide    R restart    Q quit    Enter to confirm",
        );
    }
}

#[test]
fn guide_retargets_on_pickup_and_recovers_from_wrong_turns() {
    let mut game = Vault::new();
    assert_eq!(game.hint(), None);
    game.step('h');
    assert_eq!(game.path().last(), Some((1, 3)));
    game.step('a');
    assert_eq!(game.hint(), Some("D turn right"));
    for _ in 0..32 {
        if game.escaped() {
            break;
        }
        let target = game.path().last().unwrap();
        if game.gate_open() {
            assert_eq!(MAP[target.1 as usize][target.0 as usize], b'E');
        } else {
            assert!(game.suns.contains(&Some(target)));
        }
        let key = game.hint().unwrap().chars().next().unwrap();
        game.step(key.to_ascii_lowercase());
    }
    assert!(game.escaped());
    assert_eq!(game.collected(), 2);
    assert_eq!(game.hint(), None);
    game.step('r');
    assert_eq!(game.path().next(), None);
    game.step('h');
    assert_eq!(game.path().last(), Some((1, 3)));
    game.step('h');
    assert_eq!(game.path().next(), None);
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

// Keep the transparent margin around each sprite. A single palette is
// expanded at startup, so each frame only needs the world-space pose.
fn sprite<const W: usize>(rows: &[&[u8; W]]) -> Result<Texture3d> {
    let pixels = rows
        .iter()
        .flat_map(|row| row.iter())
        .map(|byte| match byte {
            b'#' => [51, 22, 66, 255],
            b'o' => [242, 92, 43, 255],
            b'y' => [255, 193, 40, 255],
            b'w' => [255, 252, 175, 255],
            b'g' => [34, 135, 130, 255],
            b'm' => [78, 255, 203, 255],
            _ => [0; 4],
        })
        .collect();
    Texture3d::from_rgba_cutout(W, rows.len(), pixels)
}

struct Tiles {
    floor: Texture3d,
    wall: Texture3d,
    gate: Texture3d,
    sun: Texture3d,
    fern: Texture3d,
    glint: Texture3d,
    arrow: Texture3d,
}

struct Layout<'a> {
    surfaces: StaticBatch3d<'a>,
    ferns: Vec<Vec3>,
    gate: Vec3,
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
                0..=4 => [16, 21, 48],
                5 => [141, 154, 180],
                _ => [30, 26, 68],
            }
        })?;
        let sun = sprite(&[
            b".......y.......",
            b"..y...ywy...y..",
            b"..oy..ywy..yo..",
            b"...yoooooooy...",
            b"....oywwwyo....",
            b"...oywwwwwyo...",
            b".yyoyw#w#wyoyy.",
            b"ywwoyw#w#wyowwy",
            b".yyoywwwwwyoyy.",
            b"...oyyyyyyyo...",
            b"....oyyyyyo....",
            b"...yoooooooy...",
            b"..oy..oyo..yo..",
            b"..y...oyo...y..",
            b".......o.......",
        ])?;
        let fern = sprite(&[
            b".....m.....",
            b".m..mm...m.",
            b".mm.gm..mm.",
            b"..mg.g.mg..",
            b"m..mggmg..m",
            b".mm.ggg.mm.",
            b"..ggggggg..",
            b"...#####...",
            b"...#yoy#...",
            b"....###....",
        ])?;
        let glint = sprite(&[b"..y..", b"..w..", b"ywwwy", b"..w..", b"..y.."])?;
        let arrow = sprite(&[
            b"....m....",
            b"...mmm...",
            b"..mmwmm..",
            b".mmwwwmm.",
            b"mmwwwwwmm",
            b"gggmwmggg",
            b"...mwm...",
            b"...mwm...",
            b"...ggg...",
        ])?;
        Ok(Self {
            floor,
            wall,
            gate,
            sun,
            fern,
            glint,
            arrow,
        })
    }

    fn draw_guide(&self, view: &mut Render3d, panel: &UvMesh3d<'_>, game: &Vault) {
        let mut path = game.path();
        let Some((mut x, mut z)) = path.next() else {
            return;
        };
        for (next_x, next_z) in path {
            let dx = (next_x - x) as f32;
            let dz = (next_z - z) as f32;
            // Place the arrow inside the next tile so the player sees its tail.
            let pose = Transform3d {
                translation: Vec3::new(x as f32 + dx * 0.82, 0.005, z as f32 + dz * 0.82),
                rotation: Vec3::new(-FRAC_PI_2, (-dx).atan2(-dz), 0.0),
                scale: Vec3::new(0.42, 0.46, 1.0),
            };
            view.draw_textured(panel, pose, &self.arrow);
            (x, z) = (next_x, next_z);
        }
    }

    fn draw_suns(&self, view: &mut Render3d, game: &Vault, time: f32) {
        let (sin, cos) = time.sin_cos();
        let hover = Vec3::Y * (0.46 + 0.04 * sin);
        let orbit = Vec3::new(0.32 * cos, 0.23 * sin, 0.32 * sin);
        for &(x, z) in game.suns.iter().flatten() {
            let center = Vec3::new(x as f32, 0.0, z as f32) + hover;
            view.add_point_light(center, 1.3 + 0.1 * cos, Color::rgb8(255, 124, 14));
            view.draw_billboard(center, Vec2::new(0.6, 0.6), &self.sun);
            for side in [-1.0, 1.0] {
                view.draw_billboard(center + orbit * side, Vec2::new(0.12, 0.12), &self.glint);
            }
        }
    }

    // As the camera crosses the collected sun, its rays spread out of view.
    fn pickup(&self, view: &mut Render3d, player: Pose, t: f32) {
        view.add_point_light(player.eye(), 1.3 + t, Color::rgb8(255, 171, 45).with_alpha(1.0 - t));
        let (dx, dz) = DIRECTIONS[player.facing];
        let right = Vec3::new(-dz as f32, 0.0, dx as f32);
        let size = Vec2::new(0.18, 0.18) * (1.0 - t);
        for ray in 0..8 {
            let (y, x) = (ray as f32 * FRAC_PI_2 * 0.5).sin_cos();
            let offset = (right * x + Vec3::Y * y) * (0.14 + 0.35 * t);
            view.draw_billboard(player.eye() + offset, size, &self.glint);
        }
    }

    // Reuse one quad for the floor and each exposed side of a wall.
    fn layout<'a>(&'a self, panel: &'a UvMesh3d<'a>) -> Result<Layout<'a>> {
        let mut surfaces = Vec::new();
        let mut ferns = Vec::new();
        let mut gate = None;
        for (z, row) in MAP.iter().enumerate() {
            for (x, &cell) in row.iter().enumerate() {
                if cell == b'#' {
                    continue;
                }
                let center = Vec3::new(x as f32, 0.0, z as f32);
                if cell == b'+' {
                    ferns.push(center + Vec3::new(0.32, 0.15, -0.32));
                } else if cell == b'E' {
                    gate = Some(center + Vec3::Y * 0.5);
                }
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
        Ok(Layout {
            surfaces: StaticBatch3d::new(panel, &surfaces)?,
            ferns,
            gate: gate.expect("vault map has an exit"),
        })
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
    let layout = tiles.layout(&panel)?;
    let sky: Vec<_> = (0..HEIGHT / 2)
        .map(|y| {
            Color::rgb8(44, 28, 98).lerp(Color::rgb8(255, 135, 119), y as f32 / (HEIGHT / 2) as f32)
        })
        .collect();
    let mut game = Vault::new();
    let mut picked_up = false;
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
            let suns = game.collected();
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
            picked_up = game.collected() > suns;
        }
        let t = (phase + 1) as f32 / STEP as f32;
        view.camera = previous
            .camera(game.player, t * t * (3.0 - 2.0 * t))
            .expect("valid maze pose");
        view.clear();
        view.draw_static(&layout.surfaces);
        tiles.draw_guide(&mut view, &panel, &game);
        for &pot in &layout.ferns {
            view.draw_billboard(pot, Vec2::new(0.33, 0.3), &tiles.fern);
        }
        view.add_point_light(layout.gate, 1.35, game.gate_color());
        tiles.draw_suns(&mut view, &game, e.frame() as f32 * 0.08);
        if picked_up {
            tiles.pickup(&mut view, game.player, t);
        }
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
        assert!(game.escaped() && game.collected() == 2);
    }
    println!(
        "Lumen Vault — {} with {}/{} suns",
        if game.escaped() { "escaped" } else { "quit" },
        game.collected(),
        game.suns.len()
    );
    Ok(())
}
