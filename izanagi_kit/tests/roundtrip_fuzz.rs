//! Structure-aware round-trip fuzzing.
//!
//! Per arXiv:2604.01442 / arXiv:2603.00311: byte-level mutation mostly produces
//! inputs rejected by shallow validation, never reaching deep logic. A
//! generator that emits *structurally valid* content instead exercises the full
//! parse/serialize path. Here the generator builds random-but-well-formed
//! `Content`, and the oracle is the round-trip property:
//!
//!     parse(serialize(c)) ≅ c
//!
//! Deterministic via the kit's seeded RNG, so any failure reproduces in CI from
//! its seed.

use izanagi_kit::content::{Color, Content, Diagnostic, Level, Prefab, Spawn, Tile};
use izanagi_kit::{content_eq, load_level, parse, serialize, validate, SplitMix64};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Builds a well-formed `Content` from a seed. Names avoid whitespace and stay
/// within the parser's length limits, so the result is always serializable and
/// re-parseable.
fn gen_content(rng: &mut SplitMix64) -> Content {
    let mut c = Content::default();

    let n_prefabs = rng.below(4) as usize;
    let glyphs = b"@g#.r!woxYZ";
    let mut prefab_names = Vec::new();

    for i in 0..n_prefabs {
        let name = format!("p{i}");
        prefab_names.push(name.clone());
        let mut p = Prefab::new(name);
        // `extends` targets only earlier prefabs, so generated chains are
        // acyclic by construction — cycles are a validator concern, and this
        // generator produces well-formed content on purpose.
        if i > 0 && rng.below(3) == 0 {
            let base = &prefab_names[rng.below(prefab_names.len() as u32) as usize];
            p.extends = Some(base.clone());
            // An extends overlay writes only the fields it declares; mirror
            // authored content by marking exactly the fields we assign.
            if rng.below(2) == 0 {
                p.glyph = glyphs[rng.below(glyphs.len() as u32) as usize] as char;
                p.glyph_declared = true;
            }
            if rng.below(2) == 0 {
                p.color = gen_color(rng);
                p.color_declared = true;
            }
        } else {
            p.glyph = glyphs[rng.below(glyphs.len() as u32) as usize] as char;
            p.glyph_declared = true;
            p.color = gen_color(rng);
            p.color_declared = true;
        }
        let n_stats = rng.below(4) as usize;
        let mut stats = BTreeMap::new();
        for s in 0..n_stats {
            stats.insert(format!("s{s}"), rng.below(200) as i32 - 100);
        }
        p.stats = stats;
        let n_flags = rng.below(3) as usize;
        for f in 0..n_flags {
            p.flags.push(format!("f{f}"));
        }
        c.prefabs.push(p);
    }

    let n_tiles = rng.below(3) as usize;
    for i in 0..n_tiles {
        c.tiles.push(Tile {
            name: format!("t{i}"),
            glyph: glyphs[rng.below(glyphs.len() as u32) as usize] as char,
            color: gen_color(rng),
        });
    }

    let n_levels = rng.below(3) as usize;
    for i in 0..n_levels {
        let w = 1 + rng.below(8);
        let h = 1 + rng.below(6);
        let mut rows = Vec::new();
        for _ in 0..h {
            // Row cells must be exactly `w` non-space glyphs.
            let mut row = String::new();
            for _ in 0..w {
                row.push(glyphs[rng.below(glyphs.len() as u32) as usize] as char);
            }
            rows.push(row);
        }
        let mut spawns = Vec::new();
        if !prefab_names.is_empty() {
            let n_spawns = rng.below(4) as usize;
            for _ in 0..n_spawns {
                let pname = &prefab_names[rng.below(prefab_names.len() as u32) as usize];
                spawns.push(Spawn {
                    prefab: pname.clone(),
                    x: rng.below(w),
                    y: rng.below(h),
                });
            }
        }
        c.levels.push(Level {
            name: format!("l{i}"),
            width: w,
            height: h,
            rows,
            spawns,
        });
    }

    c
}

fn gen_color(rng: &mut SplitMix64) -> Color {
    Color {
        r: rng.below(256) as u8,
        g: rng.below(256) as u8,
        b: rng.below(256) as u8,
    }
}

#[test]
fn test_generated_content_roundtrips() {
    let mut rng = SplitMix64::new(0x5EED1234);
    for iter in 0..3000 {
        let original = gen_content(&mut rng);
        let text = serialize(&original);
        let (reparsed, diags) = parse(&text);
        assert!(
            diags.iter().all(|d| !d.is_error()),
            "iter {iter}: serialized content failed to re-parse: {diags:?}\n---\n{text}"
        );
        assert!(
            content_eq(&original, &reparsed),
            "iter {iter}: round-trip changed meaning\n---\n{text}"
        );
    }
}

#[test]
fn test_serialize_is_canonical_under_fuzz() {
    // serialize must be a fixed point through parse: re-serializing the
    // re-parsed content yields byte-identical text.
    let mut rng = SplitMix64::new(0xA11CE);
    for iter in 0..2000 {
        let original = gen_content(&mut rng);
        let t1 = serialize(&original);
        let (reparsed, _) = parse(&t1);
        let t2 = serialize(&reparsed);
        assert_eq!(t1, t2, "iter {iter}: serialization not canonical");
    }
}

/// Hostile single-character edits applied to serialized content. Where the
/// generator above owns *deep* coverage, mutation owns a different contract:
/// `parse` is a total function — it returns diagnostics on every input,
/// never panics, and reports the same diagnostics twice.
fn mutate(rng: &mut SplitMix64, text: &str) -> String {
    const HOSTILE: &[char] = &[
        '"', '#', '[', ']', '{', '}', ':', '=', '\t', '\r', '\0', '\\', '\u{7f}', '\u{2028}', '\'',
        '`', '@', '!', '*', '😀', ' ', 'x', '9', '-',
    ];
    let mut chars: Vec<char> = text.chars().collect();
    for _ in 0..1 + rng.below(6) {
        match rng.below(4) {
            0 | 1 if !chars.is_empty() => {
                let i = rng.below(chars.len() as u32) as usize;
                if rng.below(2) == 0 {
                    chars.remove(i);
                } else {
                    chars[i] = HOSTILE[rng.below(HOSTILE.len() as u32) as usize];
                }
            }
            2 => {
                let i = rng.below(chars.len() as u32 + 1) as usize;
                chars.insert(i, HOSTILE[rng.below(HOSTILE.len() as u32) as usize]);
            }
            3 if !chars.is_empty() => {
                chars.truncate(rng.below(chars.len() as u32) as usize);
            }
            _ => {}
        }
    }
    chars.into_iter().collect()
}

#[test]
fn test_malformed_input_never_panics_and_is_deterministic() {
    let mut rng = SplitMix64::new(0xBADCA5E);
    let mut corpus: Vec<String> = Vec::new();
    for _ in 0..64 {
        corpus.push(serialize(&gen_content(&mut rng)));
    }
    corpus.extend([
        String::new(),
        "\n\n\n".to_string(),
        "prefab".to_string(),
        "prefab p".to_string(),
        "level l 1x1\nrow @".repeat(10_000),
        "\"#[]{}".repeat(1_000),
        "😀\t".repeat(500),
    ]);
    for iter in 0..4000 {
        let base = &corpus[rng.below(corpus.len() as u32) as usize];
        let m = mutate(&mut rng, base);
        // A panic fails the test at the call site — no catch needed.
        let (parsed, d1) = parse(&m);
        let (_, d2) = parse(&m);
        let sig = |d: &[Diagnostic]| {
            d.iter()
                .map(|d| (d.line, d.col, d.severity, d.message.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            sig(&d1),
            sig(&d2),
            "iter {iter}: diagnostics differ between identical parses\n---\n{m}"
        );
        // The pipeline is total end-to-end, not just at the parser: whatever
        // Content a hostile input produced must also survive validation
        // (deterministically — its diagnostics are a stable signature) and
        // level loading without panicking.
        let v1 = validate(&parsed);
        let v2 = validate(&parsed);
        assert_eq!(
            sig(&v1),
            sig(&v2),
            "iter {iter}: validator diagnostics differ between identical runs\n---\n{m}"
        );
        for level in &parsed.levels {
            let _ = load_level(&parsed, &level.name);
        }
        // Whatever partial Content the parser produced must also survive
        // the serializer without panicking.
        let _ = serialize(&parsed);
    }
}

fn gamec_binary() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let binary = format!("gamec{}", std::env::consts::EXE_SUFFIX);
    let workspace_binary = manifest.join("../target/debug").join(&binary);
    if workspace_binary.is_file() {
        return workspace_binary;
    }
    let packaged_binary = manifest.join("target/debug").join(&binary);
    assert!(
        packaged_binary.is_file(),
        "gamec binary missing at both {workspace_binary:?} and {packaged_binary:?}"
    );
    packaged_binary
}

fn stderr_text(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// The parser's byte limit counts the whole line, while semantic row width
/// counts glyphs. A row of 255 four-byte glyphs is therefore valid at exactly
/// 1024 bytes including its unindented `row ` prefix. Canonical indentation
/// must not push that line beyond the limit: `--fmt` output has to be input
/// that `--check` itself accepts.
#[test]
fn test_gamec_fmt_output_at_line_limit_passes_check() {
    let row = "\u{1F004}".repeat(255);
    let input_text = format!("level big 255x1\nrow {row}\n");
    assert_eq!(format!("row {row}").len(), 1024);

    let unique = format!("gamec-fmt-roundtrip-{}", std::process::id());
    let input = std::env::temp_dir().join(format!("{unique}.game"));
    let formatted = std::env::temp_dir().join(format!("{unique}-formatted.game"));
    std::fs::write(&input, &input_text).expect("write round-trip input");
    let gamec = gamec_binary();

    let valid = Command::new(&gamec)
        .arg(&input)
        .output()
        .expect("run gamec validation");
    assert!(
        valid.status.success(),
        "the boundary input must be valid:\n{}",
        stderr_text(&valid)
    );

    let fmt = Command::new(&gamec)
        .arg("--fmt")
        .arg(&input)
        .output()
        .expect("run gamec --fmt");
    assert!(
        fmt.status.success(),
        "gamec --fmt rejected the valid input:\n{}",
        stderr_text(&fmt)
    );
    let formatted_text = String::from_utf8(fmt.stdout).expect("formatted output is UTF-8");
    assert!(
        formatted_text.lines().all(|line| line.len() <= 1024),
        "formatted output crosses the parser's line limit:\n{formatted_text}"
    );
    std::fs::write(&formatted, &formatted_text).expect("write formatted output");

    let check = Command::new(&gamec)
        .arg("--check")
        .arg(&formatted)
        .output()
        .expect("run gamec --check");
    assert!(
        check.status.success(),
        "gamec --check rejected gamec --fmt output:\n{}",
        stderr_text(&check)
    );

    let refmt = Command::new(&gamec)
        .arg("--fmt")
        .arg(&formatted)
        .output()
        .expect("rerun gamec --fmt");
    assert!(
        refmt.status.success(),
        "gamec --fmt rejected its own output:\n{}",
        stderr_text(&refmt)
    );
    assert_eq!(
        refmt.stdout,
        formatted_text.as_bytes(),
        "gamec --fmt is not a fixed point at the parser line limit"
    );

    std::fs::remove_file(&input).expect("remove round-trip input");
    std::fs::remove_file(&formatted).expect("remove formatted output");
}
