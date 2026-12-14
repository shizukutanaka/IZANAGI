//! SPEC §9.1: a name is a non-whitespace token of 1..=32 characters
//! (Unicode scalar values), regardless of byte length. Every grammar
//! position that takes a `name` — prefab, extends, stat, flag, tile,
//! level, spawn — applies the same limit in characters, not bytes.

use izanagi_kit::{error_count, parse};

fn jp(n: usize) -> String {
    "猫".repeat(n)
}

fn errors(src: &str) -> usize {
    let (_, d) = parse(src);
    error_count(&d)
}

#[test]
fn prefab_name_counts_characters_not_bytes() {
    // 11 Japanese characters are 33 bytes: over the old byte limit,
    // well within the 32-character limit.
    assert_eq!(errors(&format!("prefab {}", jp(11))), 0);
    assert_eq!(errors(&format!("prefab {}", jp(32))), 0);
    assert!(errors(&format!("prefab {}", jp(33))) > 0);
    assert!(errors(&format!("prefab {}", "a".repeat(33))) > 0);
}

#[test]
fn extends_base_name_counts_characters() {
    let src = format!("prefab child extends {}", jp(32));
    assert_eq!(errors(&src), 0);
    let src = format!("prefab child extends {}", jp(33));
    assert!(errors(&src) > 0);
}

#[test]
fn level_name_counts_characters() {
    let src = format!("level {} 1x1", jp(32));
    assert_eq!(errors(&src), 0);
    let src = format!("level {} 1x1", jp(33));
    assert!(errors(&src) > 0);
}

#[test]
fn tile_name_is_limited() {
    let src = format!("tile {} . #3A3A3A", jp(32));
    let (c, d) = parse(&src);
    assert_eq!(error_count(&d), 0);
    assert_eq!(c.tiles.len(), 1);
    // Previously accepted at any length.
    let src = format!("tile {} . #3A3A3A", "a".repeat(33));
    let (c, d) = parse(&src);
    assert!(error_count(&d) > 0);
    assert_eq!(c.tiles.len(), 0);
}

#[test]
fn stat_key_is_limited() {
    let src = format!("prefab p\n  stat {} 1", jp(32));
    let (c, d) = parse(&src);
    assert_eq!(error_count(&d), 0);
    assert_eq!(c.prefabs[0].stats.len(), 1);
    let src = format!("prefab p\n  stat {} 1", "a".repeat(33));
    let (c, d) = parse(&src);
    assert!(error_count(&d) > 0);
    assert_eq!(c.prefabs[0].stats.len(), 0);
}

#[test]
fn flag_name_is_limited() {
    let src = format!("prefab p\n  flag {}", jp(32));
    let (c, d) = parse(&src);
    assert_eq!(error_count(&d), 0);
    assert_eq!(c.prefabs[0].flags.len(), 1);
    let src = format!("prefab p\n  flag {}", "a".repeat(33));
    let (c, d) = parse(&src);
    assert!(error_count(&d) > 0);
    assert_eq!(c.prefabs[0].flags.len(), 0);
}

#[test]
fn spawn_prefab_name_is_limited() {
    let src = format!("level l 1x1\n  spawn {} 0 0", jp(32));
    let (c, d) = parse(&src);
    assert_eq!(error_count(&d), 0);
    assert_eq!(c.levels[0].spawns.len(), 1);
    let src = format!("level l 1x1\n  spawn {} 0 0", "a".repeat(33));
    let (c, d) = parse(&src);
    assert!(error_count(&d) > 0);
    assert_eq!(c.levels[0].spawns.len(), 0);
}
