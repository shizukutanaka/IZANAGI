//! 2D and 3D collision detection.
//!
//! AABB-vs-AABB, swept AABB, circle, ray. Returns hit info, never panics.
//! For 3D movement, [`Aabb3d`] sweeps and slides against static boxes.

use crate::math::{Rect, Vec2, Vec3};

/// Result of a swept collision.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Hit {
    /// Time of impact in `[0, 1]` along the motion vector.
    pub t: f32,
    /// Surface normal at the impact point.
    pub normal: Vec2,
}

/// Standard AABB overlap test.
pub fn aabb_vs_aabb(a: &Rect, b: &Rect) -> bool {
    a.overlaps(b)
}

/// Sweep moving rect `a` by `motion` against static rect `b`.
/// Returns the first hit, or `None` if no collision.
pub fn swept_aabb(a: &Rect, motion: Vec2, b: &Rect) -> Option<Hit> {
    // Compute entry / exit times along each axis.
    let (inv_x, inv_y);
    inv_x = if motion.x.abs() < f32::EPSILON {
        f32::INFINITY
    } else {
        1.0 / motion.x
    };
    inv_y = if motion.y.abs() < f32::EPSILON {
        f32::INFINITY
    } else {
        1.0 / motion.y
    };

    let (mut tx_entry, mut tx_exit);
    if motion.x > 0.0 {
        tx_entry = (b.x - (a.x + a.w)) * inv_x;
        tx_exit = ((b.x + b.w) - a.x) * inv_x;
    } else {
        tx_entry = ((b.x + b.w) - a.x) * inv_x;
        tx_exit = (b.x - (a.x + a.w)) * inv_x;
    }
    if motion.x.abs() < f32::EPSILON {
        // Stationary on X — entry must already overlap.
        if a.x + a.w <= b.x || a.x >= b.x + b.w {
            return None;
        }
        tx_entry = -f32::INFINITY;
        tx_exit = f32::INFINITY;
    }

    let (mut ty_entry, mut ty_exit);
    if motion.y > 0.0 {
        ty_entry = (b.y - (a.y + a.h)) * inv_y;
        ty_exit = ((b.y + b.h) - a.y) * inv_y;
    } else {
        ty_entry = ((b.y + b.h) - a.y) * inv_y;
        ty_exit = (b.y - (a.y + a.h)) * inv_y;
    }
    if motion.y.abs() < f32::EPSILON {
        if a.y + a.h <= b.y || a.y >= b.y + b.h {
            return None;
        }
        ty_entry = -f32::INFINITY;
        ty_exit = f32::INFINITY;
    }

    let entry = tx_entry.max(ty_entry);
    let exit = tx_exit.min(ty_exit);

    if entry > exit || (tx_entry < 0.0 && ty_entry < 0.0) || entry > 1.0 {
        return None;
    }

    let normal = if tx_entry > ty_entry {
        Vec2::new(if motion.x > 0.0 { -1.0 } else { 1.0 }, 0.0)
    } else {
        Vec2::new(0.0, if motion.y > 0.0 { -1.0 } else { 1.0 })
    };
    Some(Hit {
        t: entry.max(0.0),
        normal,
    })
}

/// Point inside a circle?
pub fn point_in_circle(p: Vec2, center: Vec2, radius: f32) -> bool {
    (p - center).len_sq() <= radius * radius
}

/// Two circles overlapping?
pub fn circle_vs_circle(a: Vec2, ar: f32, b: Vec2, br: f32) -> bool {
    let r = ar + br;
    (a - b).len_sq() <= r * r
}

/// Ray vs AABB. `dir` does not need to be unit length.
/// Returns hit `t` (multiply by `dir` to get the point) or `None`.
pub fn ray_vs_aabb(origin: Vec2, dir: Vec2, b: &Rect) -> Option<f32> {
    let inv_x = if dir.x.abs() < f32::EPSILON {
        f32::INFINITY
    } else {
        1.0 / dir.x
    };
    let inv_y = if dir.y.abs() < f32::EPSILON {
        f32::INFINITY
    } else {
        1.0 / dir.y
    };

    let tx1 = (b.x - origin.x) * inv_x;
    let tx2 = (b.x + b.w - origin.x) * inv_x;
    let ty1 = (b.y - origin.y) * inv_y;
    let ty2 = (b.y + b.h - origin.y) * inv_y;

    let tmin = tx1.min(tx2).max(ty1.min(ty2));
    let tmax = tx1.max(tx2).min(ty1.max(ty2));

    if tmax < 0.0 || tmin > tmax {
        None
    } else {
        Some(tmin.max(0.0))
    }
}

/// World-space axis-aligned box. Each minimum must be strictly less than
/// its maximum. Invalid or non-finite boxes do not collide.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Aabb3d {
    /// Minimum coordinates on each axis.
    pub min: Vec3,
    /// Maximum coordinates on each axis.
    pub max: Vec3,
}

/// First contact along a 3D displacement.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Hit3d {
    /// Fraction of the requested displacement in [0, 1].
    pub t: f32,
    /// Outward unit normal of the obstacle face.
    pub normal: Vec3,
}

// Keep the unrounded time for comparing hits and the exact face coordinate
// for snapping. Advancing by a rounded fraction can leave a gap or penetrate.
struct Contact {
    time: f64,
    entering_axes: usize,
    axis: usize,
    plane: f32,
}

impl Contact {
    fn priority(&self) -> (f64, usize, usize) {
        // Prefer a face to a simultaneous edge or corner. On tiled floors
        // this locks the vertical axis before testing the next tile again.
        (self.time, self.entering_axes, self.axis)
    }
}

type Bounds = [[f32; 2]; 3];

fn valid(bounds: Bounds) -> bool {
    bounds
        .iter()
        .all(|&[lo, hi]| lo.is_finite() && hi.is_finite() && lo < hi)
}

fn contact(moving: Bounds, motion: [f32; 3], obstacle: Bounds) -> Option<Contact> {
    if !valid(obstacle) {
        return None;
    }
    let mut entry = f64::NEG_INFINITY;
    let mut exit = f64::INFINITY;
    let mut entering_axes = 0;
    let mut hit_axis = 0;
    let mut plane = 0.0;
    for axis in 0..3 {
        let [lo, hi] = moving[axis];
        let [min, max] = obstacle[axis];
        let delta = f64::from(motion[axis]);
        if delta == 0.0 {
            if hi <= min || lo >= max {
                return None;
            }
            continue;
        }
        let start = (f64::from(min) - f64::from(hi)) / delta;
        let end = (f64::from(max) - f64::from(lo)) / delta;
        let enter = start.min(end);
        if enter > entry {
            entry = enter;
            entering_axes = 1;
            hit_axis = axis;
            plane = if delta > 0.0 { min } else { max };
        } else if enter == entry {
            entering_axes += 1;
        }
        exit = exit.min(start.max(end));
    }
    // An instantaneous graze has no interval of penetration.
    if !(0.0..=1.0).contains(&entry) || entry >= exit {
        return None;
    }
    Some(Contact {
        time: entry,
        entering_axes,
        axis: hit_axis,
        plane,
    })
}

impl Aabb3d {
    fn bounds(self) -> Bounds {
        [
            [self.min.x, self.max.x],
            [self.min.y, self.max.y],
            [self.min.z, self.max.z],
        ]
    }

    /// Strict overlap. Touching faces, edges and corners are disjoint.
    pub fn overlaps(&self, other: &Self) -> bool {
        let a = self.bounds();
        let b = other.bounds();
        valid(a) && valid(b) && (0..3).all(|i| a[i][0] < b[i][1] && b[i][0] < a[i][1])
    }

    /// Sweep by a finite displacement against one static box. A touch counts
    /// only when moving inward. Initial overlaps and grazing contacts are
    /// ignored. Simultaneous face hits prefer X, then Y, then Z.
    pub fn sweep(&self, motion: Vec3, obstacle: &Self) -> Option<Hit3d> {
        let motion = [motion.x, motion.y, motion.z];
        if !valid(self.bounds()) || !motion.iter().all(|v| v.is_finite()) {
            return None;
        }
        let hit = contact(self.bounds(), motion, obstacle.bounds())?;
        let axis = [Vec3::X, Vec3::Y, Vec3::Z][hit.axis];
        Some(Hit3d {
            t: hit.time as f32,
            normal: axis * -motion[hit.axis].signum(),
        })
    }

    /// Move through a static level, stopping only the components blocked by
    /// a surface. Returns the signed normal on each blocked axis, e.g. +Y
    /// when landing on a floor. Start outside the obstacles. Invalid motion
    /// or a result unrepresentable as a finite box leaves the box in place.
    ///
    /// ```
    /// use izanagi::{collide::Aabb3d, Vec3};
    /// let mut player = Aabb3d { min: Vec3::ZERO, max: Vec3::new(1.0, 2.0, 1.0) };
    /// let wall = Aabb3d { min: Vec3::new(3.0, 0.0, -5.0), max: Vec3::new(3.1, 4.0, 5.0) };
    /// let blocked = player.move_and_slide(Vec3::new(10.0, 0.0, 2.0), &[wall]);
    /// assert_eq!(blocked, -Vec3::X);
    /// assert_eq!(player.min, Vec3::new(2.0, 0.0, 2.0));
    /// ```
    pub fn move_and_slide(&mut self, motion: Vec3, obstacles: &[Self]) -> Vec3 {
        let mut bounds = self.bounds();
        let mut delta = [motion.x, motion.y, motion.z];
        if !valid(bounds) || !delta.iter().all(|v| v.is_finite()) {
            return Vec3::ZERO;
        }
        let mut blocked = [0.0; 3];
        let mut elapsed = 0.0;
        // Each contact locks one axis. Free axes keep their original path
        // and time scale, so a second contact at the same instant stays exact.
        for _ in 0..3 {
            let mut nearest: Option<Contact> = None;
            for obstacle in obstacles {
                let Some(hit) = contact(bounds, delta, obstacle.bounds()) else {
                    continue;
                };
                if hit.time < elapsed {
                    continue;
                }
                if let Some(best) = &nearest {
                    if best.priority() <= hit.priority() {
                        continue;
                    }
                }
                nearest = Some(hit);
            }
            let Some(hit) = nearest else { break };
            let i = hit.axis;
            let extent = bounds[i][1] - bounds[i][0];
            bounds[i] = if delta[i] > 0.0 {
                [hit.plane - extent, hit.plane]
            } else {
                [hit.plane, hit.plane + extent]
            };
            blocked[i] = -delta[i].signum();
            delta[i] = 0.0;
            elapsed = hit.time;
        }
        for i in 0..3 {
            bounds[i][0] += delta[i];
            bounds[i][1] += delta[i];
        }
        if !valid(bounds) {
            return Vec3::ZERO;
        }
        let [[x0, x1], [y0, y1], [z0, z1]] = bounds;
        self.min = Vec3::new(x0, y0, z0);
        self.max = Vec3::new(x1, y1, z1);
        Vec3::new(blocked[0], blocked[1], blocked[2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit_box(min: Vec3) -> Aabb3d {
        Aabb3d {
            min,
            max: min + Vec3::new(1.0, 1.0, 1.0),
        }
    }

    #[test]
    fn sweep_3d_hits_from_both_sides_on_every_axis() {
        let player = unit_box(Vec3::ZERO);
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            let obstacle = unit_box(axis * 101.0);
            let motion = axis * 10000.0;
            let hit = player.sweep(motion, &obstacle).unwrap();
            assert_eq!(
                hit,
                Hit3d {
                    t: 0.01,
                    normal: -axis
                }
            );
            let reverse = obstacle.sweep(-motion, &player).unwrap();
            assert_eq!(
                reverse,
                Hit3d {
                    t: hit.t,
                    normal: axis
                }
            );
            assert_eq!(player.sweep(axis * 100.0, &obstacle).unwrap().t, 1.0);
            assert!(player.sweep(axis * 99.0, &obstacle).is_none());
        }
    }

    #[test]
    fn sweep_3d_rejects_grazes_and_initial_penetration() {
        let player = unit_box(Vec3::ZERO);
        let wall = unit_box(Vec3::X);
        assert!(!player.overlaps(&wall));
        assert_eq!(player.sweep(Vec3::X, &wall).unwrap().t, 0.0);
        for motion in [Vec3::ZERO, -Vec3::X, Vec3::Z] {
            assert!(player.sweep(motion, &wall).is_none());
        }
        let inside = unit_box(Vec3::X * 0.5);
        assert!(player.overlaps(&inside));
        assert!(player.sweep(Vec3::X, &inside).is_none());
        // At t=0.5 X just enters while Z just exits.
        let diagonal = Vec3::new(2.0, 0.0, 2.0);
        assert!(player.sweep(diagonal, &unit_box(Vec3::X * 2.0)).is_none());
        let corner = player.sweep(diagonal, &unit_box(diagonal)).unwrap();
        assert_eq!(corner.normal, -Vec3::X);
    }

    #[test]
    fn slide_does_not_replay_a_path_before_the_first_hit() {
        let mut player = unit_box(Vec3::ZERO);
        let wall = Aabb3d {
            min: Vec3::new(5.0, 0.0, -1.0),
            max: Vec3::new(6.0, 1.0, 12.0),
        };
        // These lie along the wall. The first is already behind the player
        // when the diagonal path reaches the wall at (4, 0, 4).
        let behind = unit_box(Vec3::new(4.0, 0.0, 1.0));
        let ahead = unit_box(Vec3::new(4.0, 0.0, 8.0));
        let blocked = player.move_and_slide(Vec3::new(10.0, 0.0, 10.0), &[behind, ahead, wall]);
        assert_eq!(blocked, -Vec3::X - Vec3::Z);
        assert_eq!(player, unit_box(Vec3::new(4.0, 0.0, 7.0)));
    }

    #[test]
    fn sliding_does_not_catch_on_the_edge_of_an_adjacent_floor_tile() {
        let left = unit_box(-Vec3::Y);
        let right = unit_box(Vec3::X - Vec3::Y);
        for tiles in [[left, right], [right, left]] {
            let mut player = unit_box(Vec3::ZERO);
            let blocked = player.move_and_slide(Vec3::X - Vec3::Y, &tiles);
            assert_eq!(blocked, Vec3::Y);
            assert_eq!(player, unit_box(Vec3::X));
        }
    }

    #[test]
    fn simultaneous_three_face_stop_is_independent_of_obstacle_order() {
        let x = Aabb3d {
            min: Vec3::new(3.0, -5.0, -5.0),
            max: Vec3::new(3.01, 5.0, 5.0),
        };
        let y = Aabb3d {
            min: Vec3::new(-5.0, -3.0, -5.0),
            max: Vec3::new(5.0, -2.0, 5.0),
        };
        let z = Aabb3d {
            min: Vec3::new(-5.0, -5.0, 3.0),
            max: Vec3::new(5.0, 5.0, 4.0),
        };
        for level in [[x, y, z], [z, y, x], [y, x, z]] {
            let mut player = unit_box(Vec3::ZERO);
            let blocked = player.move_and_slide(Vec3::new(9.0, -9.0, 9.0), &level);
            assert_eq!(blocked, Vec3::new(-1.0, 1.0, -1.0));
            assert_eq!(player, unit_box(Vec3::new(2.0, -2.0, 2.0)));
            assert!(level.iter().all(|wall| !player.overlaps(wall)));
        }
    }

    #[test]
    fn malformed_boxes_and_nonfinite_motion_cannot_corrupt_position() {
        let mut player = unit_box(Vec3::ZERO);
        let invalid = Aabb3d {
            min: Vec3::ZERO,
            max: Vec3::X,
        };
        assert!(!player.overlaps(&invalid));
        assert!(player.sweep(Vec3::X, &invalid).is_none());
        for n in [f32::NAN, f32::INFINITY, f32::MAX] {
            assert_eq!(player.move_and_slide(Vec3::new(n, 0.0, 0.0), &[]), Vec3::ZERO);
            assert_eq!(player, unit_box(Vec3::ZERO));
        }
    }

    #[test]
    fn aabb_overlap_basic() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(5.0, 5.0, 10.0, 10.0);
        let c = Rect::new(20.0, 20.0, 1.0, 1.0);
        assert!(aabb_vs_aabb(&a, &b));
        assert!(!aabb_vs_aabb(&a, &c));
    }

    #[test]
    fn swept_horizontal_into_wall() {
        let player = Rect::new(0.0, 0.0, 10.0, 10.0);
        let wall = Rect::new(20.0, 0.0, 10.0, 10.0);
        let hit = swept_aabb(&player, Vec2::new(20.0, 0.0), &wall).unwrap();
        // Should hit at t = 0.5 (closes 10-unit gap with 20-unit motion).
        assert!((hit.t - 0.5).abs() < 1e-4);
        assert_eq!(hit.normal, Vec2::new(-1.0, 0.0));
    }

    #[test]
    fn swept_no_hit() {
        let a = Rect::new(0.0, 0.0, 10.0, 10.0);
        let b = Rect::new(100.0, 100.0, 10.0, 10.0);
        assert!(swept_aabb(&a, Vec2::new(1.0, 0.0), &b).is_none());
    }

    #[test]
    fn circle_overlap() {
        assert!(circle_vs_circle(Vec2::ZERO, 5.0, Vec2::new(3.0, 0.0), 5.0));
        assert!(!circle_vs_circle(Vec2::ZERO, 1.0, Vec2::new(10.0, 0.0), 1.0));
    }

    #[test]
    fn point_in_circle_test() {
        assert!(point_in_circle(Vec2::ZERO, Vec2::ZERO, 1.0));
        assert!(!point_in_circle(Vec2::new(2.0, 0.0), Vec2::ZERO, 1.0));
    }

    #[test]
    fn ray_hits_box() {
        let b = Rect::new(10.0, -5.0, 10.0, 10.0);
        let t = ray_vs_aabb(Vec2::ZERO, Vec2::X, &b).unwrap();
        assert!((t - 10.0).abs() < 1e-4);
    }

    #[test]
    fn swept_aabb_reports_a_fast_bullet_through_a_thin_wall() {
        // Tunneling is the classic swept-collision bug: 400 units of motion
        // against a 1-px wall must still register a hit.
        let bullet = Rect::new(0.0, 0.0, 2.0, 2.0);
        let wall = Rect::new(200.0, -50.0, 1.0, 100.0);
        let hit = swept_aabb(&bullet, Vec2::new(400.0, 0.0), &wall).unwrap();
        assert_eq!(hit.normal, Vec2::new(-1.0, 0.0));
    }

    #[test]
    fn swept_aabb_is_symmetric_under_swapped_roles() {
        // "a moving by m into b" is the same relative motion as "b moving by
        // -m into a": the entry test must agree either way. A sign slip in
        // one of the motion branches flips only one direction — hand-picked
        // cases never run the crossed axis combinations this sweeps.
        let mut rng = crate::rng::Rng::new(0xC011_1DE5);
        let mut hits = 0u32;
        for _ in 0..20_000 {
            let a = Rect::new(
                rng.range(-50.0, 50.0),
                rng.range(-50.0, 50.0),
                rng.range(0.5, 20.0),
                rng.range(0.5, 20.0),
            );
            let b = Rect::new(
                rng.range(-50.0, 50.0),
                rng.range(-50.0, 50.0),
                rng.range(0.5, 20.0),
                rng.range(0.5, 20.0),
            );
            let m = Vec2::new(rng.range(-400.0, 400.0), rng.range(-400.0, 400.0));
            let fwd = swept_aabb(&a, m, &b);
            let rev = swept_aabb(&b, Vec2::new(-m.x, -m.y), &a);
            assert_eq!(
                fwd.is_some(),
                rev.is_some(),
                "role-swapped sweep disagrees: a={a:?} b={b:?} m={m:?}"
            );
            if let (Some(f), Some(r)) = (fwd, rev) {
                hits += 1;
                assert!(
                    (f.t - r.t).abs() < 1e-3,
                    "swapped-role hit times diverge: {} vs {}",
                    f.t,
                    r.t
                );
            }
        }
        // The sweep must exercise both outcomes, not vacuously pass on misses.
        assert!(hits > 100, "suspiciously few hits: {hits}");
    }

    #[test]
    fn ray_misses_box() {
        let b = Rect::new(10.0, 100.0, 10.0, 10.0);
        assert!(ray_vs_aabb(Vec2::ZERO, Vec2::X, &b).is_none());
    }
}
