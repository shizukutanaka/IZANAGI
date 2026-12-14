//! `Content` -> `.game` text serializer, the inverse of [`crate::parser`].
//!
//! Having a serializer enables the strongest correctness check for the pipeline:
//! the round-trip property `parse(serialize(c)) ≅ c`. Per the property-based /
//! structure-aware fuzzing literature (arXiv:2604.01442, arXiv:2603.00311), a
//! generator that emits structurally valid values and a round-trip oracle find
//! semantic bugs that byte-level mutation cannot reach.
//!
//! Output is canonical: prefabs, then tiles, then levels, each field in a fixed
//! order. Stats are already ordered (`BTreeMap`), so the text is deterministic —
//! the same `Content` always serializes to the same bytes.

use crate::content::{Content, Level, Prefab};
use crate::parser::MAX_LINE_LEN;
use std::fmt::Write;

/// Serializes a bundle into canonical `.game` text that the parser accepts.
pub fn serialize(content: &Content) -> String {
    let mut out = String::new();

    for prefab in &content.prefabs {
        write_prefab(&mut out, prefab);
    }
    for tile in &content.tiles {
        writeln!(
            out,
            "tile {} {} {}",
            tile.name,
            tile.glyph,
            tile.color.to_hex()
        )
        .ok();
    }
    for level in &content.levels {
        write_level(&mut out, level);
    }
    out
}

fn write_child_line(out: &mut String, body: String) {
    if body.len() + 2 <= MAX_LINE_LEN {
        writeln!(out, "  {body}").ok();
    } else {
        writeln!(out, "{body}").ok();
    }
}

fn write_prefab(out: &mut String, p: &Prefab) {
    match &p.extends {
        Some(base) => writeln!(out, "prefab {} extends {}", p.name, base).ok(),
        None => writeln!(out, "prefab {}", p.name).ok(),
    };
    // An `extends` prefab serializes only the fields it authored — writing the
    // resolved values would flatten the overlay and a re-parse would produce
    // different declared flags. Standalone prefabs always write both lines,
    // which is what keeps the canonical form byte-identical to before.
    if p.extends.is_none() || p.glyph_declared {
        write_child_line(out, format!("glyph {}", p.glyph));
    }
    if p.extends.is_none() || p.color_declared {
        write_child_line(out, format!("color {}", p.color.to_hex()));
    }
    for (key, value) in &p.stats {
        write_child_line(out, format!("stat {key} {value}"));
    }
    for flag in &p.flags {
        write_child_line(out, format!("flag {flag}"));
    }
}

fn write_level(out: &mut String, lv: &Level) {
    writeln!(out, "level {} {}x{}", lv.name, lv.width, lv.height).ok();
    for row in &lv.rows {
        write_child_line(out, format!("row {row}"));
    }
    for s in &lv.spawns {
        write_child_line(out, format!("spawn {} {} {}", s.prefab, s.x, s.y));
    }
}

/// Semantic equality for round-trip checking. Compares the authored meaning,
/// not incidental representation. (Parsing always sets a prefab glyph/color, so
/// a freshly built `Prefab` with defaults round-trips to the same values.)
pub fn content_eq(a: &Content, b: &Content) -> bool {
    prefabs_eq(a, b) && tiles_eq(a, b) && levels_eq(a, b)
}

/// Returns a human-readable description of the first semantic difference
/// between `a` and `b`, or `None` when they are equal under [`content_eq`].
/// Use this to diagnose round-trip failures: instead of knowing only that two
/// `Content` values differ, callers learn *where* the first divergence is.
pub fn first_diff(a: &Content, b: &Content) -> Option<String> {
    if a.prefabs.len() != b.prefabs.len() {
        return Some(format!(
            "prefab count {} vs {}",
            a.prefabs.len(),
            b.prefabs.len()
        ));
    }
    if a.tiles.len() != b.tiles.len() {
        return Some(format!("tile count {} vs {}", a.tiles.len(), b.tiles.len()));
    }
    if a.levels.len() != b.levels.len() {
        return Some(format!(
            "level count {} vs {}",
            a.levels.len(),
            b.levels.len()
        ));
    }
    for (i, (pa, pb)) in a.prefabs.iter().zip(&b.prefabs).enumerate() {
        if pa.name != pb.name {
            return Some(format!("prefab[{i}].name {:?} vs {:?}", pa.name, pb.name));
        }
        if pa.glyph != pb.glyph {
            return Some(format!(
                "prefab[{i}].glyph {:?} vs {:?}",
                pa.glyph, pb.glyph
            ));
        }
        if pa.color != pb.color {
            return Some(format!(
                "prefab[{i}].color {:?} vs {:?}",
                pa.color, pb.color
            ));
        }
        if pa.stats != pb.stats {
            return Some(format!("prefab[{i}].stats differ"));
        }
        if pa.flags != pb.flags {
            return Some(format!("prefab[{i}].flags differ"));
        }
        if pa.extends != pb.extends {
            return Some(format!(
                "prefab[{i}].extends {:?} vs {:?}",
                pa.extends, pb.extends
            ));
        }
        if let Some(d) = declared_diff(pa, pb, i) {
            return Some(d);
        }
    }
    for (i, (ta, tb)) in a.tiles.iter().zip(&b.tiles).enumerate() {
        if ta.name != tb.name {
            return Some(format!("tile[{i}].name {:?} vs {:?}", ta.name, tb.name));
        }
        if ta.glyph != tb.glyph {
            return Some(format!("tile[{i}].glyph {:?} vs {:?}", ta.glyph, tb.glyph));
        }
        if ta.color != tb.color {
            return Some(format!("tile[{i}].color {:?} vs {:?}", ta.color, tb.color));
        }
    }
    for (i, (la, lb)) in a.levels.iter().zip(&b.levels).enumerate() {
        if la.name != lb.name {
            return Some(format!("level[{i}].name {:?} vs {:?}", la.name, lb.name));
        }
        if la.width != lb.width {
            return Some(format!("level[{i}].width {} vs {}", la.width, lb.width));
        }
        if la.height != lb.height {
            return Some(format!("level[{i}].height {} vs {}", la.height, lb.height));
        }
        if la.rows != lb.rows {
            return Some(format!("level[{i}].rows differ"));
        }
        if la.spawns.len() != lb.spawns.len() {
            return Some(format!(
                "level[{i}].spawn count {} vs {}",
                la.spawns.len(),
                lb.spawns.len()
            ));
        }
        for (j, (sa, sb)) in la.spawns.iter().zip(&lb.spawns).enumerate() {
            if sa.prefab != sb.prefab || sa.x != sb.x || sa.y != sb.y {
                return Some(format!(
                    "level[{i}].spawn[{j}] ({},{},{}) vs ({},{},{})",
                    sa.prefab, sa.x, sa.y, sb.prefab, sb.x, sb.y
                ));
            }
        }
    }
    None
}

/// Collect **all** semantic differences between `a` and `b` as human-readable
/// strings, in the order they are discovered. Returns an empty `Vec` when
/// `content_eq(a, b)` is `true`. Unlike [`first_diff`], which stops at the
/// first divergence, `diff` provides a complete picture — useful for "show
/// all errors after a failed round-trip" debugging and structured test output.
pub fn diff(a: &Content, b: &Content) -> Vec<String> {
    let mut out = Vec::new();
    if a.prefabs.len() != b.prefabs.len() {
        out.push(format!(
            "prefab count {} vs {}",
            a.prefabs.len(),
            b.prefabs.len()
        ));
    }
    if a.tiles.len() != b.tiles.len() {
        out.push(format!("tile count {} vs {}", a.tiles.len(), b.tiles.len()));
    }
    if a.levels.len() != b.levels.len() {
        out.push(format!(
            "level count {} vs {}",
            a.levels.len(),
            b.levels.len()
        ));
    }
    for (i, (pa, pb)) in a.prefabs.iter().zip(&b.prefabs).enumerate() {
        if pa.name != pb.name {
            out.push(format!("prefab[{i}].name {:?} vs {:?}", pa.name, pb.name));
        }
        if pa.glyph != pb.glyph {
            out.push(format!(
                "prefab[{i}].glyph {:?} vs {:?}",
                pa.glyph, pb.glyph
            ));
        }
        if pa.color != pb.color {
            out.push(format!(
                "prefab[{i}].color {:?} vs {:?}",
                pa.color, pb.color
            ));
        }
        if pa.stats != pb.stats {
            out.push(format!("prefab[{i}].stats differ"));
        }
        if pa.flags != pb.flags {
            out.push(format!("prefab[{i}].flags differ"));
        }
        if pa.extends != pb.extends {
            out.push(format!(
                "prefab[{i}].extends {:?} vs {:?}",
                pa.extends, pb.extends
            ));
        }
        if let Some(d) = declared_diff(pa, pb, i) {
            out.push(d);
        }
    }
    for (i, (ta, tb)) in a.tiles.iter().zip(&b.tiles).enumerate() {
        if ta.name != tb.name {
            out.push(format!("tile[{i}].name {:?} vs {:?}", ta.name, tb.name));
        }
        if ta.glyph != tb.glyph {
            out.push(format!("tile[{i}].glyph {:?} vs {:?}", ta.glyph, tb.glyph));
        }
        if ta.color != tb.color {
            out.push(format!("tile[{i}].color {:?} vs {:?}", ta.color, tb.color));
        }
    }
    for (i, (la, lb)) in a.levels.iter().zip(&b.levels).enumerate() {
        if la.name != lb.name {
            out.push(format!("level[{i}].name {:?} vs {:?}", la.name, lb.name));
        }
        if la.width != lb.width {
            out.push(format!("level[{i}].width {} vs {}", la.width, lb.width));
        }
        if la.height != lb.height {
            out.push(format!("level[{i}].height {} vs {}", la.height, lb.height));
        }
        if la.rows != lb.rows {
            out.push(format!("level[{i}].rows differ"));
        }
        if la.spawns.len() != lb.spawns.len() {
            out.push(format!(
                "level[{i}].spawn count {} vs {}",
                la.spawns.len(),
                lb.spawns.len()
            ));
        }
        for (j, (sa, sb)) in la.spawns.iter().zip(&lb.spawns).enumerate() {
            if sa.prefab != sb.prefab || sa.x != sb.x || sa.y != sb.y {
                out.push(format!(
                    "level[{i}].spawn[{j}] ({},{},{}) vs ({},{},{})",
                    sa.prefab, sa.x, sa.y, sb.prefab, sb.x, sb.y
                ));
            }
        }
    }
    out
}

/// Declared-flag differences matter only under `extends`, where they decide
/// whether a field is an override or inherited; on a standalone prefab they
/// are bookkeeping with no semantic content (the serializer writes both
/// fields regardless), so they are not compared there.
fn declared_diff(a: &Prefab, b: &Prefab, i: usize) -> Option<String> {
    if a.extends.is_none() && b.extends.is_none() {
        return None;
    }
    if a.glyph_declared != b.glyph_declared {
        return Some(format!(
            "prefab[{i}].glyph_declared {} vs {}",
            a.glyph_declared, b.glyph_declared
        ));
    }
    if a.color_declared != b.color_declared {
        return Some(format!(
            "prefab[{i}].color_declared {} vs {}",
            a.color_declared, b.color_declared
        ));
    }
    None
}

fn prefabs_eq(a: &Content, b: &Content) -> bool {
    if a.prefabs.len() != b.prefabs.len() {
        return false;
    }
    a.prefabs.iter().zip(&b.prefabs).all(|(x, y)| {
        x.name == y.name
            && x.glyph == y.glyph
            && x.color == y.color
            && x.stats == y.stats
            && x.flags == y.flags
            && x.extends == y.extends
            && declared_diff(x, y, 0).is_none()
    })
}

fn tiles_eq(a: &Content, b: &Content) -> bool {
    if a.tiles.len() != b.tiles.len() {
        return false;
    }
    a.tiles
        .iter()
        .zip(&b.tiles)
        .all(|(x, y)| x.name == y.name && x.glyph == y.glyph && x.color == y.color)
}

fn levels_eq(a: &Content, b: &Content) -> bool {
    if a.levels.len() != b.levels.len() {
        return false;
    }
    a.levels.iter().zip(&b.levels).all(|(x, y)| {
        x.name == y.name
            && x.width == y.width
            && x.height == y.height
            && x.rows == y.rows
            && x.spawns.len() == y.spawns.len()
            && x.spawns
                .iter()
                .zip(&y.spawns)
                .all(|(s, t)| s.prefab == t.prefab && s.x == t.x && s.y == t.y)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parser::parse;

    const SAMPLE: &str = "\
prefab goblin
  glyph g
  color #F85149
  stat atk 3
  stat hp 10
  flag hostile
tile floor . #3A3A3A
level cave 5x3
  row #####
  row #.g.#
  row #####
  spawn goblin 2 1
";

    #[test]
    fn test_roundtrip_sample() {
        let (c1, d1) = parse(SAMPLE);
        assert!(d1.iter().all(|x| !x.is_error()));
        let text = serialize(&c1);
        let (c2, d2) = parse(&text);
        assert!(
            d2.iter().all(|x| !x.is_error()),
            "serialized text must re-parse: {d2:?}"
        );
        assert!(content_eq(&c1, &c2), "round-trip must preserve meaning");
    }

    #[test]
    fn test_serialize_is_idempotent() {
        let (c1, _) = parse(SAMPLE);
        let t1 = serialize(&c1);
        let (c2, _) = parse(&t1);
        let t2 = serialize(&c2);
        assert_eq!(
            t1, t2,
            "serialize∘parse∘serialize == serialize (canonical form)"
        );
    }

    #[test]
    fn test_empty_content_roundtrips() {
        let c = Content::default();
        let (c2, _) = parse(&serialize(&c));
        assert!(content_eq(&c, &c2));
    }

    #[test]
    fn test_content_eq_detects_difference() {
        let (a, _) = parse(SAMPLE);
        let (b, _) = parse("prefab x\n  glyph x\n");
        assert!(!content_eq(&a, &b));
    }

    #[test]
    fn test_first_diff_equal_content_is_none() {
        let (c1, _) = parse(SAMPLE);
        let (c2, _) = parse(SAMPLE);
        assert!(first_diff(&c1, &c2).is_none());
    }

    #[test]
    fn test_first_diff_detects_prefab_count_mismatch() {
        let (a, _) = parse(SAMPLE);
        let (b, _) = parse("tile floor . #3A3A3A\n");
        let diff = first_diff(&a, &b);
        assert!(diff.is_some());
        assert!(
            diff.as_ref().unwrap().contains("prefab count"),
            "got: {diff:?}"
        );
    }

    #[test]
    fn test_first_diff_detects_level_row_change() {
        let (a, _) = parse(SAMPLE);
        let modified = SAMPLE.replace("  row #.g.#", "  row #####");
        let (b, _) = parse(&modified);
        let d = first_diff(&a, &b);
        assert!(d.is_some());
        assert!(d.as_ref().unwrap().contains("rows"), "got: {d:?}");
    }

    #[test]
    fn test_diff_equal_content_is_empty() {
        let (c1, _) = parse(SAMPLE);
        let (c2, _) = parse(SAMPLE);
        assert!(diff(&c1, &c2).is_empty());
    }

    #[test]
    fn test_diff_collects_count_mismatch() {
        let (a, _) = parse(SAMPLE);
        let (b, _) = parse("tile floor . #3A3A3A\n");
        let ds = diff(&a, &b);
        assert!(!ds.is_empty(), "expected at least one diff");
        assert!(ds.iter().any(|s| s.contains("prefab count")), "got: {ds:?}");
    }

    #[test]
    fn test_diff_reports_row_change() {
        let (a, _) = parse(SAMPLE);
        let modified = SAMPLE.replace("  row #.g.#", "  row #####");
        let (b, _) = parse(&modified);
        let ds = diff(&a, &b);
        assert!(ds.iter().any(|s| s.contains("rows")), "got: {ds:?}");
    }

    // --- diagnostics must agree with content_eq (no false "equal") ---

    #[test]
    fn test_first_diff_detects_spawn_change() {
        // Same name/rows/dims, different spawn position. content_eq is false,
        // so first_diff must report it (not None).
        let (a, _) = parse(SAMPLE);
        let modified = SAMPLE.replace("  spawn goblin 2 1", "  spawn goblin 3 1");
        let (b, _) = parse(&modified);
        assert!(!content_eq(&a, &b), "spawn change must break content_eq");
        let d = first_diff(&a, &b);
        assert!(
            d.is_some(),
            "first_diff must not report None when content_eq is false (spawn)"
        );
    }

    #[test]
    fn test_first_diff_detects_level_dimension_change() {
        let (a, _) = parse(SAMPLE);
        let modified = SAMPLE.replace("level cave 5x3", "level cave 9x3");
        let (b, _) = parse(&modified);
        assert!(!content_eq(&a, &b), "width change must break content_eq");
        assert!(
            first_diff(&a, &b).is_some(),
            "first_diff must not report None when content_eq is false (width)"
        );
    }

    #[test]
    fn test_first_diff_detects_tile_change() {
        let (a, _) = parse(SAMPLE);
        let modified = SAMPLE.replace("tile floor . #3A3A3A", "tile floor , #3A3A3A");
        let (b, _) = parse(&modified);
        assert!(
            !content_eq(&a, &b),
            "tile glyph change must break content_eq"
        );
        assert!(
            first_diff(&a, &b).is_some(),
            "first_diff must not report None when content_eq is false (tile)"
        );
    }

    #[test]
    fn test_diff_detects_spawn_change() {
        let (a, _) = parse(SAMPLE);
        let modified = SAMPLE.replace("  spawn goblin 2 1", "  spawn goblin 3 1");
        let (b, _) = parse(&modified);
        assert!(!content_eq(&a, &b));
        assert!(
            !diff(&a, &b).is_empty(),
            "diff must not be empty when content_eq is false (spawn)"
        );
    }

    #[test]
    fn test_diff_detects_level_dimension_change() {
        let (a, _) = parse(SAMPLE);
        let modified = SAMPLE.replace("level cave 5x3", "level cave 5x9");
        let (b, _) = parse(&modified);
        assert!(!content_eq(&a, &b));
        assert!(
            !diff(&a, &b).is_empty(),
            "diff must not be empty when content_eq is false (height)"
        );
    }

    // --- extends ---

    const EXTENDS_SAMPLE: &str = "\
prefab enemy
  glyph e
  color #FF0000
  stat hp 10
  flag hostile
prefab boss extends enemy
  stat hp 50
  flag elite
";

    #[test]
    fn test_serialize_output_is_pinned_byte_exact() {
        // Roundtrip and idempotence both survive a self-consistent format
        // change — e.g. `stat` emitted before `glyph`, or `#ffffff` in
        // lowercase — because parse+serialize+parse+serialize agree either
        // way. But saved .game files and diff-based reviews see the drift.
        // Canonicality means *the text itself* is stable, so pin it.
        let (c, d) = parse(SAMPLE);
        assert!(d.iter().all(|x| !x.is_error()), "fixture must parse: {d:?}");
        let expected = "\
prefab goblin
  glyph g
  color #F85149
  stat atk 3
  stat hp 10
  flag hostile
tile floor . #3A3A3A
level cave 5x3
  row #####
  row #.g.#
  row #####
  spawn goblin 2 1
";
        assert_eq!(
            serialize(&c),
            expected,
            "canonical serialized text changed — the format drifted"
        );
    }

    #[test]
    fn test_extends_roundtrip_preserves_overlay() {
        let (c1, d1) = parse(EXTENDS_SAMPLE);
        assert!(d1.iter().all(|x| !x.is_error()));
        let text = serialize(&c1);
        // Canonical form keeps the overlay: no resolved glyph/color line is
        // emitted for the child.
        assert!(text.contains("prefab boss extends enemy"));
        assert!(
            !text.contains("prefab boss extends enemy\n  glyph"),
            "resolved fields must not flatten into the overlay:\n{text}"
        );
        let (c2, d2) = parse(&text);
        assert!(d2.iter().all(|x| !x.is_error()), "diags: {d2:?}");
        assert!(content_eq(&c1, &c2), "round-trip must preserve extends");
        // The resolved meaning round-trips too.
        assert_eq!(
            c1.resolve_prefab("boss").unwrap().unwrap().stats,
            c2.resolve_prefab("boss").unwrap().unwrap().stats
        );
    }

    #[test]
    fn test_extends_serialize_is_idempotent() {
        let (c1, _) = parse(EXTENDS_SAMPLE);
        let t1 = serialize(&c1);
        let (c2, _) = parse(&t1);
        assert_eq!(t1, serialize(&c2), "canonical form must be a fixed point");
    }

    #[test]
    fn test_first_diff_detects_extends_change() {
        let (a, _) = parse(EXTENDS_SAMPLE);
        let (b, _) = parse(&EXTENDS_SAMPLE.replace("extends enemy", "extends potion"));
        assert!(!content_eq(&a, &b));
        assert!(first_diff(&a, &b).unwrap().contains("extends"));
    }

    #[test]
    fn test_first_diff_detects_declared_flag_change() {
        // Same resolved fields, different declared-ness under extends.
        let (a, _) = parse("prefab a\n  glyph g\nprefab b extends a\n  glyph x\n");
        let (b, _) = parse("prefab a\n  glyph g\nprefab b extends a\n");
        assert!(!content_eq(&a, &b));
        assert!(first_diff(&a, &b).is_some());
    }

    #[test]
    fn test_diagnostics_agree_with_content_eq_on_each_field() {
        // Exhaustive: for every single-field mutation that breaks content_eq,
        // both diagnostics must be non-None / non-empty.
        let mutations = [
            ("  glyph g", "  glyph h"),                       // prefab glyph
            ("  color #F85149", "  color #FFFFFF"),           // prefab color
            ("  stat hp 10", "  stat hp 99"),                 // prefab stat value
            ("  flag hostile", "  flag passive"),             // prefab flag
            ("tile floor . #3A3A3A", "tile floor . #FFFFFF"), // tile color
            ("level cave 5x3", "level den 5x3"),              // level name
            ("  spawn goblin 2 1", "  spawn goblin 2 2"),     // spawn y
        ];
        for (from, to) in mutations {
            let (a, _) = parse(SAMPLE);
            let (b, _) = parse(&SAMPLE.replace(from, to));
            if content_eq(&a, &b) {
                continue; // mutation didn't change meaning; skip
            }
            assert!(
                first_diff(&a, &b).is_some(),
                "first_diff None for mutation {from:?} -> {to:?}"
            );
            assert!(
                !diff(&a, &b).is_empty(),
                "diff empty for mutation {from:?} -> {to:?}"
            );
        }
    }
}
