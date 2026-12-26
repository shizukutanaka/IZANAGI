//! Tilemap — grid-based world storage with camera-culled rendering.
//!
//! ```
//! use izanagi::tilemap::Tilemap;
//!
//! let mut map = Tilemap::new(20, 15, 16.0); // 20×15 tiles, 16px each
//! map.set(5, 3, 1); // place tile id 1 at grid (5, 3)
//! assert_eq!(map.get(5, 3), 1);
//! ```

use crate::math::{Rect, Vec2};
use std::collections::VecDeque;

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Unreachable,
    Goal,
    North,
    East,
    South,
    West,
}

/// A snapshot of shortest four-way routes to the nearest goal. Each tile
/// stores a single step shared by all agents. Rebuild with [Tilemap::flow_field]
/// when obstacles or goals change.
pub struct FlowField {
    cols: i32,
    rows: i32,
    steps: Vec<Step>,
}

impl FlowField {
    fn index(&self, col: i32, row: i32) -> Option<usize> {
        if col < 0 || row < 0 || col >= self.cols || row >= self.rows {
            return None;
        }
        Some(row as usize * self.cols as usize + col as usize)
    }

    /// Walk from (col, row) to a goal, including both endpoints, without
    /// allocating. A blocked, unreachable or out-of-bounds start yields no
    /// tiles. Use `path_from(col, row).nth(1)` for just the next move.
    pub fn path_from(&self, col: i32, row: i32) -> impl Iterator<Item = (i32, i32)> + '_ {
        let mut next = Some((col, row));
        std::iter::from_fn(move || {
            let (x, y) = next.take()?;
            next = match self.steps[self.index(x, y)?] {
                Step::Unreachable => return None,
                Step::Goal => None,
                Step::North => Some((x, y - 1)),
                Step::East => Some((x + 1, y)),
                Step::South => Some((x, y + 1)),
                Step::West => Some((x - 1, y)),
            };
            Some((x, y))
        })
    }
}

/// A flat grid of tile IDs. 0 = empty/air.
pub struct Tilemap {
    tiles: Vec<u16>,
    /// Grid width in tiles.
    pub cols: u32,
    /// Grid height in tiles.
    pub rows: u32,
    /// Pixel size of each tile (square).
    pub tile_size: f32,
}

impl Tilemap {
    /// New tilemap, all tiles 0 (empty). Panics if `cols * rows` cannot
    /// be allocated — an explicit constructor failure, same policy as
    /// [`crate::sprite::Animation::new`]'s empty-frames assert.
    pub fn new(cols: u32, rows: u32, tile_size: f32) -> Self {
        // `cols * rows` must be widened before multiplying: in u32 it wraps
        // at ~4.3e9 and produces an undersized vec whose bounds checks
        // against `cols`/`rows` still pass — `get`/`set` then panic on the
        // real index, far from the actual mistake.
        let len = (cols as usize).checked_mul(rows as usize);
        assert!(len.is_some(), "tilemap {cols}x{rows} does not fit in memory");
        Self {
            tiles: vec![0; len.unwrap_or(0)],
            cols,
            rows,
            tile_size: tile_size.max(1.0),
        }
    }

    /// Get tile ID at grid coordinate. Returns 0 for out-of-bounds.
    pub fn get(&self, col: i32, row: i32) -> u16 {
        if col < 0 || row < 0 || col >= self.cols as i32 || row >= self.rows as i32 {
            return 0;
        }
        self.tiles[row as usize * self.cols as usize + col as usize]
    }

    /// Set tile ID. No-op for out-of-bounds.
    pub fn set(&mut self, col: i32, row: i32, id: u16) {
        if col < 0 || row < 0 || col >= self.cols as i32 || row >= self.rows as i32 {
            return;
        }
        self.tiles[row as usize * self.cols as usize + col as usize] = id;
    }

    /// Fill a rectangular region with `id`.
    pub fn fill(&mut self, col: i32, row: i32, w: u32, h: u32, id: u16) {
        for r in row..row + h as i32 {
            for c in col..col + w as i32 {
                self.set(c, r, id);
            }
        }
    }

    /// World-space bounding box of the entire map.
    pub fn world_rect(&self) -> Rect {
        Rect::new(0.0, 0.0, self.cols as f32 * self.tile_size, self.rows as f32 * self.tile_size)
    }

    /// World position of the top-left corner of tile (col, row).
    pub fn tile_world_pos(&self, col: i32, row: i32) -> Vec2 {
        Vec2::new(col as f32 * self.tile_size, row as f32 * self.tile_size)
    }

    /// Grid coordinate of the tile containing world point `p`.
    pub fn world_to_tile(&self, p: Vec2) -> (i32, i32) {
        ((p.x / self.tile_size).floor() as i32, (p.y / self.tile_size).floor() as i32)
    }

    /// Iterate tiles visible in `view` (world-space rect), yielding (col, row, id).
    /// Skips empty (id == 0) tiles.
    pub fn visible_tiles<'a>(&'a self, view: &Rect) -> impl Iterator<Item = (i32, i32, u16)> + 'a {
        let ts = self.tile_size;
        let c0 = ((view.x / ts).floor() as i32).max(0);
        let r0 = ((view.y / ts).floor() as i32).max(0);
        let c1 = (((view.x + view.w) / ts).ceil() as i32).min(self.cols as i32);
        let r1 = (((view.y + view.h) / ts).ceil() as i32).min(self.rows as i32);

        (r0..r1).flat_map(move |r| {
            (c0..c1).filter_map(move |c| {
                let id = self.get(c, r);
                if id != 0 {
                    Some((c, r, id))
                } else {
                    None
                }
            })
        })
    }

    /// Is the tile at (col, row) solid (id != 0)?
    pub fn is_solid(&self, col: i32, row: i32) -> bool {
        self.get(col, row) != 0
    }

    /// Is the world-space point inside any solid tile?
    pub fn is_solid_at(&self, p: Vec2) -> bool {
        let (c, r) = self.world_to_tile(p);
        self.is_solid(c, r)
    }

    /// Route through empty tiles to any of the given (col, row) goals.
    /// Ignores solid, duplicate and out-of-bounds goals. Equal distances
    /// favor earlier goals, expanding north, east, south, west from each.
    /// One breadth-first search builds routes for the entire map.
    pub fn flow_field(&self, goals: &[(i32, i32)]) -> FlowField {
        let mut field = FlowField {
            cols: self.cols as i32,
            rows: self.rows as i32,
            steps: vec![Step::Unreachable; self.tiles.len()],
        };
        let mut queue = VecDeque::new();
        let mut visit = |x, y, step, queue: &mut VecDeque<_>| {
            if let Some(index) = field.index(x, y) {
                if self.tiles[index] == 0 && field.steps[index] == Step::Unreachable {
                    field.steps[index] = step;
                    queue.push_back((x, y));
                }
            }
        };
        for &(x, y) in goals {
            visit(x, y, Step::Goal, &mut queue);
        }
        while let Some((x, y)) = queue.pop_front() {
            // Each newly reached neighbor points back toward its parent.
            visit(x, y - 1, Step::South, &mut queue);
            visit(x + 1, y, Step::West, &mut queue);
            visit(x, y + 1, Step::North, &mut queue);
            visit(x - 1, y, Step::East, &mut queue);
        }
        field
    }

    /// Total non-empty tile count.
    pub fn tile_count(&self) -> usize {
        self.tiles.iter().filter(|&&t| t != 0).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_roundtrip() {
        let mut m = Tilemap::new(10, 10, 16.0);
        m.set(3, 4, 42);
        assert_eq!(m.get(3, 4), 42);
        assert_eq!(m.get(0, 0), 0);
    }

    #[test]
    fn oob_returns_zero_and_is_noop() {
        let mut m = Tilemap::new(5, 5, 16.0);
        assert_eq!(m.get(-1, 0), 0);
        m.set(-1, 0, 99); // no panic
        m.set(100, 100, 99); // no panic
    }

    #[test]
    fn fill_region() {
        let mut m = Tilemap::new(10, 10, 16.0);
        m.fill(1, 1, 3, 2, 7);
        assert_eq!(m.get(1, 1), 7);
        assert_eq!(m.get(3, 2), 7);
        assert_eq!(m.get(0, 0), 0);
        assert_eq!(m.tile_count(), 6);
    }

    #[test]
    fn world_to_tile_roundtrip() {
        let m = Tilemap::new(20, 20, 16.0);
        let (c, r) = m.world_to_tile(Vec2::new(48.5, 32.1));
        assert_eq!(c, 3);
        assert_eq!(r, 2);
    }

    #[test]
    fn visible_tiles_skips_empty() {
        let mut m = Tilemap::new(10, 10, 16.0);
        m.set(2, 2, 1);
        m.set(3, 3, 2);
        let view = Rect::new(0.0, 0.0, 160.0, 160.0);
        let tiles: Vec<_> = m.visible_tiles(&view).collect();
        assert_eq!(tiles.len(), 2);
    }

    #[test]
    #[should_panic]
    fn absurd_dimensions_fail_at_construction() {
        // u32::MAX² tiles: the old `cols * rows` u32 multiply wrapped to 1
        // and returned a tilemap claiming ~4.3 billion columns backed by a
        // 1-element vec — `get`/`set` then panicked on their own indexing.
        // The failure must happen here, in the constructor.
        let _ = Tilemap::new(u32::MAX, u32::MAX, 16.0);
    }

    #[test]
    fn field_respects_goal_order_and_ignores_invalid_targets() {
        let mut map = Tilemap::new(5, 2, 16.0);
        map.set(2, 1, 3);
        let left = (0, 0);
        let right = (4, 0);
        let field = map.flow_field(&[(2, 1), (-1, 0), (5, 0), left, left, right]);
        assert_eq!(field.path_from(2, 0).collect::<Vec<_>>(), [(2, 0), (1, 0), left]);
        assert_eq!(field.path_from(3, 0).nth(1), Some(right));
        assert_eq!(field.path_from(4, 0).collect::<Vec<_>>(), [right]);
        assert_eq!(field.path_from(2, 1).next(), None);
        assert_eq!(field.path_from(5, 0).next(), None);
        assert_eq!(field.path_from(0, -1).next(), None);
        assert_eq!(map.flow_field(&[right, left]).path_from(2, 0).nth(1), Some((3, 0)));
    }

    #[test]
    fn field_detours_without_diagonals_and_snapshots_passability() {
        let mut map = Tilemap::new(3, 3, 1.0);
        map.set(1, 1, 1);
        let goal = [(2, 1)];
        let field = map.flow_field(&goal);
        map.fill(1, 0, 1, 3, 1);
        assert_eq!(
            field.path_from(0, 1).collect::<Vec<_>>(),
            [(0, 1), (0, 0), (1, 0), (2, 0), (2, 1)]
        );
        assert_eq!(map.flow_field(&goal).path_from(0, 1).next(), None);
        assert_eq!(map.flow_field(&[]).path_from(2, 1).next(), None);
        assert_eq!(
            Tilemap::new(0, 0, 1.0)
                .flow_field(&goal)
                .path_from(0, 0)
                .next(),
            None
        );
    }

    #[test]
    fn solid_at() {
        let mut m = Tilemap::new(10, 10, 16.0);
        m.set(1, 1, 1);
        assert!(m.is_solid_at(Vec2::new(20.0, 20.0))); // inside tile (1,1)
        assert!(!m.is_solid_at(Vec2::new(0.5, 0.5))); // tile (0,0) is empty
    }
}
