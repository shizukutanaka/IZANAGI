//! Wavefront OBJ geometry — the plain-text 3-D mesh format: `v x y z`
//! vertices, `vt u v` texture coords, `vn x y z` normals, and `f`
//! faces whose vertices are `v`/`v/vt`/`v//vn`/`v/vt/vn` triples,
//! 1-indexed (negative = relative to the most recent element).
//! [`load_mesh`] groups triangles by `usemtl` in file order. Neither
//! loader opens external material files. Object names, groups, smoothing
//! groups and `#` comments are skipped.
//!
//! Coordinates are [`Fixed`], parsed by decimal-digit arithmetic — no
//! floats. Faces retain the original polygon and per-corner indices.
//! Use [`Obj::triangulate`] for concave faces or [`Obj::triangles`] for
//! a position-only fan on convex faces.
//!
//! ```
//! use izanagi_kit::obj::{parse, Obj};
//!
//! let m = parse("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n").unwrap();
//! assert_eq!(m.v.len(), 4);
//! assert_eq!(m.triangles().len(), 2); // quad → fan
//! ```

use crate::fixed::Fixed;
use crate::{poly, segment};
use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;
use std::vec::Vec;

/// A face vertex with zero-based position, optional texture and optional normal indices.
pub type FaceVertex = (u32, Option<u32>, Option<u32>);

/// One vertex in a single-index draw buffer. Missing attributes stay absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshVertex {
    /// Model-space position.
    pub position: [Fixed; 3],
    /// Texture coordinates as authored, without a vertical flip.
    pub uv: Option<[Fixed; 2]>,
    /// Model-space normal as authored, without normalization.
    pub normal: Option<[Fixed; 3]>,
}

/// Consecutive triangles sharing a material, suitable for one draw call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MeshPart {
    /// Name following `usemtl`, or `None` before any material selection.
    pub material: Option<String>,
    /// Half-open range into [`IndexedMesh::triangles`].
    pub triangles: Range<usize>,
}

/// Geometry prepared for rendering. Indices refer to complete vertices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IndexedMesh {
    /// Vertices in order of first use by the emitted triangles.
    pub vertices: Vec<MeshVertex>,
    /// Zero-based indices in the original winding order.
    pub triangles: Vec<[usize; 3]>,
    /// Nonempty, disjoint ranges covering every triangle in order.
    pub parts: Vec<MeshPart>,
}

/// First failing line in an OBJ document.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjError {
    /// One-based line number, counting blank lines and comments.
    pub line: usize,
    /// Description of the invalid record or geometry.
    pub message: &'static str,
}

impl fmt::Display for ObjError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "OBJ line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ObjError {}

/// The parsed model.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Obj {
    /// `v` positions.
    pub v: Vec<[Fixed; 3]>,
    /// `vt` texture coordinates.
    pub vt: Vec<[Fixed; 2]>,
    /// `vn` normals.
    pub vn: Vec<[Fixed; 3]>,
    /// `f` faces (polygons, ≥3 vertices each, in file order).
    pub f: Vec<Vec<FaceVertex>>,
}

impl Obj {
    /// Triangulate simple faces, including concave polygons. Preserves face
    /// order, winding and each corner's position, texture and normal indices.
    /// The largest-area axis projection determines the outline, including
    /// for slightly non-planar faces. Holes within a face are unsupported.
    ///
    /// Returns `None` for invalid indices, a degenerate projected face or
    /// a self-intersection. An empty mesh produces an empty triangle list.
    ///
    /// ```
    /// use izanagi_kit::obj::parse;
    ///
    /// let model = parse("v 0 0 0\nv 4 0 0\nv 2 1 0\nv 4 3 0\nv 0 3 0\nf 1 2 3 4 5").unwrap();
    /// let triangles = model.triangulate().unwrap();
    /// assert_eq!(triangles.len(), 3);
    /// let indices = triangles[0].map(|corner| corner.0 as usize);
    /// assert!(indices.iter().all(|&i| i < model.v.len()));
    /// ```
    pub fn triangulate(&self) -> Option<Vec<[FaceVertex; 3]>> {
        let mut triangles = Vec::with_capacity(self.f.len());
        let mut outline = Vec::new();
        for face in &self.f {
            self.emit_face(face, &mut outline, |triangle| triangles.push(triangle))
                .ok()?;
        }
        Some(triangles)
    }

    fn emit_face(
        &self,
        face: &[FaceVertex],
        outline: &mut Vec<(i32, i32)>,
        mut emit: impl FnMut([FaceVertex; 3]),
    ) -> Result<(), &'static str> {
        let (u, v) = self
            .projection(face)
            .ok_or("invalid indices or zero-area face")?;
        if face.len() == 3 {
            emit([face[0], face[1], face[2]]);
            return Ok(());
        }
        outline.clear();
        for &(index, _, _) in face {
            let p = self.v[index as usize];
            outline.push((p[u].raw(), p[v].raw()));
        }
        // Try the same diagonals as ear_clip, in the same order. Two
        // nonzero triangles of equal winding have their opposite corners
        // strictly on different sides of the diagonal, so the quad is
        // simple. This also handles a concavity or a collinear corner.
        if let &[a, b, c, d] = outline.as_slice() {
            let same_turn = |x: i128, y: i128| x != 0 && x.signum() == y.signum();
            if same_turn(poly::orient(d, a, b), poly::orient(b, c, d)) {
                emit([face[3], face[0], face[1]]);
                emit([face[1], face[2], face[3]]);
            } else if same_turn(poly::orient(a, b, c), poly::orient(a, c, d)) {
                emit([face[0], face[1], face[2]]);
                emit([face[0], face[2], face[3]]);
            } else {
                return Err("face has overlapping vertices or intersecting edges");
            }
            return Ok(());
        }
        if !simple_outline(outline) {
            return Err("face has overlapping vertices or intersecting edges");
        }
        for (a, b, c) in poly::ear_clip(outline).ok_or("cannot triangulate face")? {
            emit([face[a], face[b], face[c]]);
        }
        Ok(())
    }

    // Sum cross products around the closed ring. Each component is twice
    // the signed area on one coordinate plane. Using the entire face also
    // handles polygons whose first three vertices are collinear.
    fn projection(&self, face: &[FaceVertex]) -> Option<(usize, usize)> {
        let position = |index: u32| {
            self.v
                .get(index as usize)
                .map(|p| p.map(|coord| i128::from(coord.raw())))
        };
        let mut prev = position(face.last()?.0)?;
        let mut area = [0i128; 3];
        for &(index, uv, normal) in face {
            if let Some(i) = uv {
                self.vt.get(i as usize)?;
            }
            if let Some(i) = normal {
                self.vn.get(i as usize)?;
            }
            let p = position(index)?;
            area[0] += prev[1] * p[2] - prev[2] * p[1];
            area[1] += prev[2] * p[0] - prev[0] * p[2];
            area[2] += prev[0] * p[1] - prev[1] * p[0];
            prev = p;
        }
        let [x, y, z] = area.map(i128::abs);
        if x == 0 && y == 0 && z == 0 {
            None
        } else if x >= y && x >= z {
            Some((1, 2))
        } else if y >= z {
            Some((2, 0))
        } else {
            Some((0, 1))
        }
    }

    /// Fan-triangulated faces as index triples into `v`. For concave faces
    /// use [`Self::triangulate`] to keep triangles inside the outline.
    pub fn triangles(&self) -> Vec<[u32; 3]> {
        let mut out = Vec::new();
        for face in &self.f {
            if face.len() < 3 {
                continue;
            }
            for i in 1..face.len() - 1 {
                out.push([face[0].0, face[i].0, face[i + 1].0]);
            }
        }
        out
    }
    /// Axis-aligned bounding box; `None` when there are no vertices.
    pub fn bbox(&self) -> Option<([Fixed; 3], [Fixed; 3])> {
        let mut it = self.v.iter();
        let first = *it.next()?;
        let mut lo = first;
        let mut hi = first;
        for &p in it {
            for i in 0..3 {
                if p[i] < lo[i] {
                    lo[i] = p[i];
                }
                if p[i] > hi[i] {
                    hi[i] = p[i];
                }
            }
        }
        Some((lo, hi))
    }
}

// Ear clipping assumes a simple polygon. Check non-neighboring edges,
// including the closing edge, before asking it to generate triangles.
fn simple_outline(points: &[(i32, i32)]) -> bool {
    let n = points.len();
    for i in 0..n {
        let a = points[i];
        let b = points[(i + 1) % n];
        if a == b {
            return false;
        }
        for j in i + 2..n {
            let next = (j + 1) % n;
            if next != i && segment::segments_intersect(a, b, points[j], points[next]) {
                return false;
            }
        }
    }
    true
}

fn num(s: &str) -> Option<Fixed> {
    let b = s.as_bytes();
    let mut i = 0;
    let neg = match b.first() {
        Some(b'-') => {
            i = 1;
            true
        }
        Some(b'+') => {
            i = 1;
            false
        }
        _ => false,
    };
    let mut ip: i64 = 0;
    let mut saw = false;
    while i < b.len() && b[i].is_ascii_digit() {
        ip = ip.checked_mul(10)?.checked_add((b[i] - b'0') as i64)?;
        saw = true;
        i += 1;
    }
    // Integer coordinates don't need decimal scaling or wide division.
    if saw && i == b.len() {
        let whole = i32::try_from(if neg { -ip } else { ip }).ok()?;
        return Some(Fixed::from_raw(whole.checked_mul(Fixed::ONE.raw())?));
    }
    let mut fn_: i64 = 0;
    let mut fd: i64 = 1;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            fn_ = fn_.checked_mul(10)?.checked_add((b[i] - b'0') as i64)?;
            fd = fd.checked_mul(10)?;
            if fd > 1_000_000_000_000 {
                return None;
            }
            saw = true;
            i += 1;
        }
    }
    // Optional exponent `e±d`
    let mut exp: i64 = 0;
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        let eneg = match b.get(i) {
            Some(b'-') => {
                i += 1;
                true
            }
            Some(b'+') => {
                i += 1;
                false
            }
            _ => false,
        };
        let mut esaw = false;
        while i < b.len() && b[i].is_ascii_digit() {
            exp = exp.checked_mul(10)?.checked_add((b[i] - b'0') as i64)?;
            esaw = true;
            i += 1;
        }
        if !esaw || exp > 20 {
            return None;
        }
        if eneg {
            exp = -exp;
        }
    }
    if !saw || i != b.len() {
        return None;
    }
    let mut num128 = (ip as i128) * (fd as i128) + fn_ as i128;
    let mut den = fd as i128;
    if exp >= 0 {
        for _ in 0..exp {
            num128 = num128.checked_mul(10)?;
        }
    } else {
        for _ in 0..-exp {
            den = den.checked_mul(10)?;
        }
    }
    let raw = num128.checked_mul(65536)? / den;
    let signed = if neg { -raw } else { raw };
    Some(Fixed::from_raw(i32::try_from(signed).ok()?))
}

/// `1`/`2/3`/`2//3`/`2/3/4` → `(v, vt, vn)` resolved to 0-based.
/// `n` is the count of the attribute's elements so far (for negative
/// indexing).
fn face_vertex(tok: &str, nv: usize, nt: usize, nn: usize) -> Option<FaceVertex> {
    let mut parts = tok.split('/');
    let v = idx(parts.next()?, nv)?;
    let vt = match parts.next() {
        Some("") => None,
        Some(s) => Some(idx(s, nt)?),
        None => None,
    };
    let vn = match parts.next() {
        Some("") | None => None,
        Some(s) => Some(idx(s, nn)?),
    };
    if parts.next().is_some() {
        return None;
    }
    Some((v, vt, vn))
}

fn idx(s: &str, count: usize) -> Option<u32> {
    let i: i64 = s.parse().ok()?;
    let r = if i > 0 {
        i.checked_sub(1)?
    } else if i < 0 {
        (count as i64).checked_add(i)?
    } else {
        return None;
    };
    if r < 0 || r >= count as i64 || r > u32::MAX as i64 {
        return None;
    }
    Some(r as u32)
}

/// Parse the whole document, retaining polygons and separate attribute tables.
/// Returns `None` for malformed records. Use [`load_mesh`] for line diagnostics
/// and validation of face geometry.
pub fn parse(src: &str) -> Option<Obj> {
    read(src, |model, face, _| {
        model.f.push(std::mem::take(face));
        Ok(())
    })
    .ok()
}

/// Parse and triangulate OBJ text into a single-index mesh. Corners share a
/// vertex only when position, texture and normal indices all match. Unused
/// positions are omitted. A document without faces produces an empty mesh.
///
/// Uses the same projection and geometry checks as [`Obj::triangulate`].
/// The first invalid record or face fails the whole import.
///
/// ```
/// use izanagi_kit::obj::load_mesh;
///
/// let mesh = load_mesh("v 0 0 0\nv 1 0 0\nv 0 1 0\nusemtl Jade\nf -3 -2 -1").unwrap();
/// let part = &mesh.parts[0];
/// assert_eq!(part.material.as_deref(), Some("Jade"));
/// assert_eq!(mesh.triangles[part.triangles.clone()], [[0, 1, 2]]);
/// ```
pub fn load_mesh(src: &str) -> Result<IndexedMesh, ObjError> {
    let mut mesh = IndexedMesh::default();
    // Most positions have just one UV/normal pair. Look it up directly
    // and keep a separate ordered map only for additional seam vertices.
    // Allocate the table in small blocks so an OBJ referencing a handful
    // of distant positions doesn't allocate an entry for every unused one.
    const BLOCK: usize = 128;
    let mut primary = Vec::new();
    let mut seams = BTreeMap::new();
    let mut outline = Vec::new();
    read(src, |model, face, material| {
        let start = mesh.triangles.len();
        primary.resize_with(model.v.len().div_ceil(BLOCK), || None);
        model.emit_face(face, &mut outline, |triangle| {
            let corners = triangle.map(|(v, vt, vn)| {
                let mut insert = || {
                    let index = mesh.vertices.len();
                    mesh.vertices.push(MeshVertex {
                        position: model.v[v as usize],
                        uv: vt.map(|i| model.vt[i as usize]),
                        normal: vn.map(|i| model.vn[i as usize]),
                    });
                    index
                };
                let block =
                    primary[v as usize / BLOCK].get_or_insert_with(|| Box::new([None; BLOCK]));
                let entry = block[v as usize % BLOCK].get_or_insert_with(|| (vt, vn, insert()));
                if (entry.0, entry.1) == (vt, vn) {
                    entry.2
                } else {
                    *seams.entry((v, vt, vn)).or_insert_with(insert)
                }
            });
            mesh.triangles.push(corners);
        })?;
        let end = mesh.triangles.len();
        match mesh.parts.last_mut() {
            Some(part) if part.material.as_deref() == material => part.triangles.end = end,
            _ => mesh.parts.push(MeshPart {
                material: material.map(str::to_owned),
                triangles: start..end,
            }),
        }
        Ok(())
    })?;
    Ok(mesh)
}

// Resolve relative indices immediately. The mesh path consumes each face
// on its source line, without retaining another copy of all polygons.
fn read(
    src: &str,
    mut on_face: impl FnMut(&mut Obj, &mut Vec<FaceVertex>, Option<&str>) -> Result<(), &'static str>,
) -> Result<Obj, ObjError> {
    let mut o = Obj::default();
    let mut material = None;
    let mut face = Vec::new();
    for (i, raw) in src.trim_start_matches('\u{feff}').lines().enumerate() {
        let error = |message| ObjError {
            line: i + 1,
            message,
        };
        let line = raw.split_once('#').map_or(raw, |(prefix, _)| prefix).trim();
        let mut it = line.split_whitespace();
        let Some(kw) = it.next() else { continue };
        let mut coord = || {
            it.next()
                .and_then(num)
                .ok_or_else(|| error("missing or invalid coordinate"))
        };
        match kw {
            "v" => o.v.push([coord()?, coord()?, coord()?]),
            "vt" => o.vt.push([coord()?, coord()?]),
            "vn" => o.vn.push([coord()?, coord()?, coord()?]),
            "f" => {
                face.clear();
                for tok in it {
                    face.push(
                        face_vertex(tok, o.v.len(), o.vt.len(), o.vn.len())
                            .ok_or_else(|| error("invalid position, texture or normal index"))?,
                    );
                }
                if face.len() < 3 {
                    return Err(error("face needs at least three corners"));
                }
                on_face(&mut o, &mut face, material).map_err(error)?;
            }
            "usemtl" => {
                let name = line[kw.len()..].trim();
                material = (!name.is_empty()).then_some(name);
            }
            "o" | "g" | "s" | "mtllib" | "l" | "p" | "curv" | "surf" => {}
            _ => return Err(error("unsupported OBJ directive")),
        }
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_fast_path_matches_general_clipping_including_invalid_rings() {
        let mut model = Obj::default();
        model.f.push((0..4).map(|i| (i, None, None)).collect());
        // All four-corner walks on a 3x3 grid, including both windings,
        // reflex vertices, bow ties, repeated points and flat angles.
        for mut code in 0..9usize.pow(4) {
            let points = [(); 4].map(|_| {
                let index = code % 9;
                code /= 9;
                ((index % 3) as i32, (index / 3) as i32)
            });
            model.v = points
                .map(|(x, y)| [Fixed::from_raw(x), Fixed::from_raw(y), Fixed::ZERO])
                .to_vec();
            let expected = if simple_outline(&points) {
                poly::ear_clip(&points).map(|tris| {
                    tris.into_iter()
                        .map(|(a, b, c)| [a, b, c])
                        .collect::<Vec<_>>()
                })
            } else {
                None
            };
            let actual = model.triangulate().map(|tris| {
                tris.into_iter()
                    .map(|tri| tri.map(|v| v.0 as usize))
                    .collect::<Vec<_>>()
            });
            assert_eq!(actual, expected, "{points:?}");
        }
    }

    #[test]
    fn interleaved_positions_and_sparse_references_reuse_the_same_indices() {
        let mut src = String::from("v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n");
        src.push_str(&"v 0 0 0\n".repeat(512));
        src.push_str("v 0 0 1\nf 1 -1 2\nf 1 2 3\n");
        let mesh = load_mesh(&src).unwrap();
        assert_eq!(mesh.vertices.len(), 4);
        assert_eq!(mesh.triangles, [[0, 1, 2], [0, 3, 1], [0, 1, 2]]);
    }

    #[test]
    fn mesh_reuses_corners_but_splits_uv_and_normal_seams() {
        let source = "\u{feff}v 0 0 0\r\nv 1 0 0\nv 0 1 0\nv 0 0 1\nv 99 99 99\n\
                      vt 0 0\nvt 1 1\nvn 0 0 1\nvn 0 1 0\n\
                      f 1/1/1 2/2/1 3 # front\n\
                      usemtl Jade Stone # trim comment\n\
                      f -5/2/1 4 -4/2/1\n\
                      usemtl Jade Stone\nf 1/1/2 3 4\n\
                      usemtl Bronze\nf 2/2/1 4 3\n";
        let mesh = load_mesh(source).unwrap();
        assert_eq!(mesh, load_mesh(source).unwrap());
        assert_eq!(mesh.vertices.len(), 6);
        assert_eq!(mesh.triangles, [[0, 1, 2], [3, 4, 1], [5, 2, 4], [1, 4, 2]]);
        assert_eq!(mesh.vertices[0].position, mesh.vertices[3].position);
        assert_eq!(mesh.vertices[3].uv, Some([Fixed::ONE; 2]));
        assert_eq!(
            mesh.vertices[5].normal,
            Some([Fixed::ZERO, Fixed::ONE, Fixed::ZERO])
        );
        assert_eq!(mesh.vertices[2].normal, None);
        assert_eq!(mesh.vertices[2].uv, None);
        assert_eq!(mesh.parts.len(), 3);
        assert_eq!(mesh.parts[0].material, None);
        assert_eq!(mesh.parts[0].triangles, 0..1);
        assert_eq!(mesh.parts[1].material.as_deref(), Some("Jade Stone"));
        assert_eq!(mesh.parts[1].triangles, 1..3);
        assert_eq!(mesh.parts[2].triangles, 3..4);
    }

    #[test]
    fn mesh_diagnostics_point_to_the_first_bad_record() {
        let prefix = "# test\r\n\r\nv 0 0 0\nv 4 3 0\nv 0 3 0\nv 2 0 0\nf 1 2 3\n";
        for (record, reason) in [
            ("v 0 0 Q", "coordinate"),
            ("f 1 2", "three corners"),
            ("f 1 2 -5", "index"),
            ("f 1 2 3//1", "index"),
            ("f 1 2 1", "zero-area"),
            ("f 1 2 3 4", "intersecting"),
            ("unknown", "directive"),
        ] {
            let err = load_mesh(&format!("{prefix}{record}\nv bad")).unwrap_err();
            assert_eq!(err.line, 8);
            assert!(err.message.contains(reason), "{err}");
            assert!(err.to_string().starts_with("OBJ line 8:"));
        }
        assert_eq!(load_mesh("v 0 1 2").unwrap(), IndexedMesh::default());
    }

    #[test]
    fn fixed_endpoints_and_rescaled_mantissas() {
        let model = parse("v -32768 32767.99999 40000e-1").unwrap();
        assert_eq!(model.v[0], [Fixed::MIN, Fixed::MAX, Fixed::from_int(4000)]);
        assert!(parse("v 32768 0 0").is_none());
        assert!(parse("v -32769 0 0").is_none());
    }

    #[test]
    fn concave_faces_preserve_winding_and_do_not_cover_the_notch() {
        // U-shaped face. A fan from vertex 1 spans the central cutout.
        let outline = [
            (0, 0),
            (3, 0),
            (3, 3),
            (2, 3),
            (2, 1),
            (1, 1),
            (1, 3),
            (0, 3),
        ];
        for (u, v, depth) in [(0, 1, 2), (1, 2, 0), (2, 0, 1)] {
            let mut model = Obj::default();
            for &(x, y) in &outline {
                let mut p = [Fixed::ZERO; 3];
                p[u] = Fixed::from_raw(x * 8);
                p[v] = Fixed::from_raw(y * 8);
                p[depth] = Fixed::from_raw(7 + x - y);
                model.v.push(p);
            }
            model.f.push((0..8).map(|i| (i, None, None)).collect());
            for sign in [1, -1] {
                let triangles = model.triangulate().unwrap();
                assert_eq!(triangles.len(), 6);
                let mut total = 0;
                for triangle in triangles {
                    let projected = triangle.map(|corner| outline[corner.0 as usize]);
                    let area = poly::area2(&projected);
                    assert_eq!(area.signum(), sign);
                    total += area;
                    // Double the coordinates to probe the middle of the notch.
                    let scaled = projected.map(|(x, y)| (2 * x, 2 * y));
                    assert_eq!(
                        poly::point_in_polygon((3, 4), &scaled),
                        poly::PointLocation::Outside
                    );
                }
                assert_eq!(total, sign * 14);
                model.f[0].reverse();
            }
        }
    }

    #[test]
    fn face_order_and_corner_attributes_survive_seams() {
        let model = parse(
            "v 0 0 0\nv 2 0 0\nv 2 2 0\nv 0 2 0\nv 0 0 3\n\
             vt 0 0\nvt 1 1\nvn 0 0 1\nvn 0 1 0\n\
             f -5/1/1 -4/2/1 -3//1 -2\nf 1/2/2 5//2 2/1/2\n",
        )
        .unwrap();
        let triangles = model.triangulate().unwrap();
        assert_eq!(triangles.len(), 3);
        for corner in &model.f[0] {
            assert!(triangles[..2].iter().flatten().any(|c| c == corner));
        }
        assert_eq!(&triangles[2][..], &model.f[1]);
    }

    #[test]
    fn collinear_prefix_and_full_fixed_range_are_supported() {
        let mut model =
            parse("v -1 0 0\nv 0 0 0\nv 1 0 0\nv 1 1 0\nv -1 1 0\nf 1 2 3 4 5").unwrap();
        for p in &mut model.v {
            p[0] = Fixed::from_raw(match p[0].raw().signum() {
                -1 => i32::MIN,
                1 => i32::MAX,
                _ => 0,
            });
            p[1] = Fixed::from_raw(if p[1] == Fixed::ZERO {
                i32::MIN
            } else {
                i32::MAX
            });
        }
        let triangles = model.triangulate().unwrap();
        assert_eq!(triangles.len(), 3);
        for triangle in triangles {
            let points = triangle.map(|(i, _, _)| {
                let [x, y, _] = model.v[i as usize];
                (x.raw(), y.raw())
            });
            assert!(poly::area2(&points) > 0);
        }
    }

    #[test]
    fn invalid_face_rejects_the_whole_mesh() {
        assert_eq!(Obj::default().triangulate(), Some(Vec::new()));
        let mut model = parse("v 0 0 0\nv 4 3 0\nv 0 3 0\nv 2 0 0\nf 1 2 3\nf 1 2 3 4").unwrap();
        // Asymmetric bow tie has nonzero signed area.
        assert!(model.triangulate().is_none());
        for invalid in [
            (u32::MAX, None, None),
            (0, Some(0), None),
            (0, None, Some(0)),
            (1, None, None),
        ] {
            model.f[1] = vec![invalid, (1, None, None), (2, None, None)];
            assert!(model.triangulate().is_none());
        }
    }

    #[test]
    fn quad_fans_into_two_triangles() {
        let m = parse("v 0 0 0\nv 1 0 0\nv 1 1 0\nv 0 1 0\nf 1 2 3 4\n").unwrap();
        assert_eq!(m.v.len(), 4);
        assert_eq!(m.triangles(), vec![[0, 1, 2], [0, 2, 3]]);
        let (lo, hi) = m.bbox().unwrap();
        assert_eq!(lo, [Fixed::ZERO; 3]);
        assert_eq!(hi, [Fixed::ONE, Fixed::ONE, Fixed::ZERO]);
    }

    #[test]
    fn full_vertex_forms() {
        let m = parse(
            "v 0 0 0\nv 1 0 0\nv 1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvn 0 0 1\n\
             f 1/1/1 2/2/1 3/3/1\nf 1/1 2/2 3/3\nf 1//1 2//1 3//1\nf 1 2 3\n",
        )
        .unwrap();
        assert_eq!(m.f.len(), 4);
        assert_eq!(m.f[0][0], (0, Some(0), Some(0)));
        assert_eq!(m.f[1][0], (0, Some(0), None));
        assert_eq!(m.f[2][0], (0, None, Some(0)));
        assert_eq!(m.f[3][0], (0, None, None));
    }

    #[test]
    fn negative_indices_are_relative() {
        let m = parse("v 0 0 0\nv 1 0 0\nv 1 1 0\nf -3 -2 -1\n").unwrap();
        assert_eq!(
            m.f[0],
            vec![(0, None, None), (1, None, None), (2, None, None)]
        );
    }

    #[test]
    fn comments_and_skipped_directives() {
        let m = parse(
            "# cube\no Cube\nmtllib m.mtl\ng g1\ns off\nusemtl M\nv 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 3\n",
        )
        .unwrap();
        assert_eq!(m.v.len(), 3);
    }

    #[test]
    fn malformed_rejected() {
        for bad in [
            "v 0 0\n",
            "v x 0 0\n",
            "v 0 0 0\nf 1 2\n",
            "v 0 0 0\nf 0 1 2\n",
            "v 0 0 0\nf 2 1 1\n", // index 2 out of range
            "v 0 0 0\nf 1/9 1 1\n",
            "v 0 0 0\nf -4 1 1\n",
            "q 1 2 3\n",
            "v 0 0 0\nf 1/2/3/4 1 1\n",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn empty_is_empty() {
        let m = parse("").unwrap();
        assert_eq!(m.bbox(), None);
        assert!(m.triangles().is_empty());
    }

    #[test]
    fn exponent_and_precision() {
        let m = parse("v 1e0 -2.5 0.125\n").unwrap();
        assert_eq!(m.v[0][0], Fixed::ONE);
        assert_eq!(m.v[0][1], Fixed::from_ratio(-5, 2));
        assert_eq!(m.v[0][2], Fixed::from_ratio(1, 8));
    }

    #[test]
    fn determinism_twice() {
        let src = "v 0 0 0\nv 1 0 0\nv 1 1 0\nf 1 2 3\n";
        assert_eq!(parse(src), parse(src));
    }
}
