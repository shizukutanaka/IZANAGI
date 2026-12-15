//! Prism Trail. Collect all three gold prisms and reach the pink tile.
//! Each tile disappears when you leave it.
//!
//! Run with `--play` (WASD then Enter, R to restart, Q to quit) or
//! `--terminal` for a replay. The default runs the same replay headlessly.

use izanagi::backend::TerminalBackend;
use izanagi::{Camera3d, Color, Engine, Mesh3d, Render3d, Result, Transform3d, Vec3};
use std::collections::VecDeque;
use std::io;

const BOARD: [[u8; 7]; 5] = [
    *b".*.. .G",
    *b".  ....",
    *b"...*...",
    *b". . . .",
    *b"... .*.",
];
const REPLAY: &str = "wwwwdddssdssddwwww";
const WIDTH: u32 = 80;
const HEIGHT: u32 = 40;
const STEP: u64 = 8;

struct Game {
    tiles: [[u8; 7]; 5],
    player: (usize, usize),
    collected: u8,
}

impl Game {
    fn new() -> Self {
        Self {
            tiles: BOARD,
            player: (0, 4),
            collected: 0,
        }
    }

    fn won(&self) -> bool {
        let (x, z) = self.player;
        self.tiles[z][x] == b'G' && self.collected == 3
    }

    fn step(&mut self, command: char) {
        let (x, z) = self.player;
        let next = match command {
            'w' if z > 0 => (x, z - 1),
            's' if z + 1 < self.tiles.len() => (x, z + 1),
            'a' if x > 0 => (x - 1, z),
            'd' if x + 1 < self.tiles[z].len() => (x + 1, z),
            'r' => {
                *self = Self::new();
                return;
            }
            _ => return,
        };
        let tile = self.tiles[next.1][next.0];
        if tile == b' ' || (tile == b'G' && self.collected < 3) {
            return;
        }
        self.tiles[z][x] = b' ';
        self.player = next;
        if tile == b'*' {
            self.collected += 1;
            self.tiles[next.1][next.0] = b'.';
        }
    }

    fn draw(&self, view: &mut Render3d, cube: &Mesh3d, prism: &Mesh3d, angle: f32) {
        view.clear();
        for (z, row) in self.tiles.iter().enumerate() {
            for (x, &tile) in row.iter().enumerate() {
                let base = Vec3::new(x as f32 - 3.0, 0.0, z as f32 - 2.0);
                let color = match tile {
                    b' ' => continue,
                    b'G' => Color::rgb8(255, 88, 155),
                    b'*' => Color::rgb8(32, 163, 174),
                    _ if (x + z) % 2 == 0 => Color::rgb8(104, 149, 220),
                    _ => Color::rgb8(82, 119, 194),
                };
                let mut block = |offset, scale, color| {
                    view.draw_mesh(
                        cube,
                        Transform3d {
                            translation: base + offset,
                            scale,
                            ..Transform3d::default()
                        },
                        color,
                    );
                };
                block(Vec3::Y * -0.2, Vec3::new(0.86, 0.4, 0.86), color);
                if (x, z) == self.player {
                    block(Vec3::Y * 0.4, Vec3::new(0.68, 0.8, 0.68), Color::WHITE);
                    block(
                        Vec3::new(0.0, 0.52, 0.35),
                        Vec3::new(0.5, 0.24, 0.08),
                        Color::rgb8(7, 24, 65),
                    );
                }
                if tile == b'*' {
                    view.draw_mesh(
                        prism,
                        Transform3d {
                            translation: base + Vec3::Y * 0.72,
                            rotation: Vec3::Y * angle,
                            scale: Vec3::new(0.45, 0.65, 0.45),
                        },
                        Color::rgb8(255, 203, 51),
                    );
                }
            }
        }
    }
}

fn main() -> Result<()> {
    let play = std::env::args().any(|arg| arg == "--play");
    let terminal = play || std::env::args().any(|arg| arg == "--terminal");
    let mut engine = if terminal {
        let backend = TerminalBackend::new()
            .size(WIDTH, HEIGHT / 2)
            .canvas(WIDTH as f32, HEIGHT as f32)
            .no_quit();
        Engine::with_backend(Box::new(backend))
    } else {
        Engine::new()
    };
    engine.render.resize(WIDTH, HEIGHT);
    engine.render.set_clear(Color::rgb8(10, 15, 39));
    let camera = Camera3d::look_at(Vec3::new(2.1, 7.8, 8.8), Vec3::ZERO, Vec3::Y, 0.51, 0.1)?;
    let mut view = Render3d::new(WIDTH, HEIGHT, camera)?;
    view.light_direction = Vec3::new(-0.5, 1.0, 0.3);
    let cube = Mesh3d::cube();
    let prism = Mesh3d::new(
        vec![Vec3::Y, -Vec3::Y, Vec3::X, Vec3::Z, -Vec3::X, -Vec3::Z],
        vec![
            [0, 3, 2],
            [0, 4, 3],
            [0, 5, 4],
            [0, 2, 5],
            [1, 2, 3],
            [1, 3, 4],
            [1, 4, 5],
            [1, 5, 2],
        ],
    )?;
    let mut game = Game::new();
    let mut line = String::new();
    let mut commands = VecDeque::new();
    if !play {
        commands.extend(REPLAY.chars());
    }
    engine.run(|e| {
        if e.frame() > 0 && e.frame() % STEP == 0 {
            if play && commands.is_empty() {
                line.clear();
                if !matches!(io::stdin().read_line(&mut line), Ok(n) if n > 0) {
                    e.quit();
                    return;
                }
                commands.extend(line.trim().chars());
            }
            match commands.pop_front().map(|c| c.to_ascii_lowercase()) {
                None if !play => e.quit(),
                Some('q') => e.quit(),
                Some(command) => game.step(command),
                None => {}
            }
        }
        game.draw(&mut view, &cube, &prism, e.frame() as f32 * 0.1);
        view.blit(&mut e.render, 0.0, 0.0);
        let status = format!(
            "PRISM TRAIL    Gold {}/3    Collect all, then reach pink. Tiles vanish!",
            game.collected
        );
        e.render.text(0.0, HEIGHT as f32, 1.0, Color::WHITE, status);
        if play {
            e.render.text(
                0.0,
                HEIGHT as f32,
                1.0,
                Color::WHITE,
                "WASD + Enter to move    R restart    Q quit",
            );
        }
        if game.won() {
            e.quit();
        }
    })?;
    if !play {
        assert!(game.won());
    }
    println!(
        "Prism Trail: {}/3 prisms, {}",
        game.collected,
        if game.won() { "cleared!" } else { "quit" }
    );
    Ok(())
}
