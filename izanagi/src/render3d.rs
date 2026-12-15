//! Opaque and cutout 3D meshes and billboards on the immediate-mode draw list.
//!
//! Build meshes once. Each frame, [clear](Render3d::clear) the depth buffer,
//! [draw](Render3d::draw_mesh) the instances, then [blit](Render3d::blit)
//! before drawing the HUD. Coordinates are right handed, with +Y up for a
//! conventional camera looking down -Z. Screen coordinates start at top left.

use crate::{Color, Error, Render, Result, Vec2, Vec3};

/// A perspective camera with a positive near distance and no far plane.
#[derive(Clone, Copy, Debug)]
pub struct Camera3d {
    eye: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    focal: f32,
    near: f32,
}

impl Camera3d {
    /// Aim at a world point. The vertical field of view is in radians, in
    /// (0, π). Rejects invalid lenses, coincident points and parallel up axes.
    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3, fov_y: f32, near: f32) -> Result<Self> {
        let forward = (target - eye).normalize();
        let right = forward.cross(up).normalize();
        let focal = 1.0 / (0.5 * fov_y).tan();
        if !finite(right)
            || right == Vec3::ZERO
            || !finite(forward)
            || !(0.0..std::f32::consts::PI).contains(&fov_y)
            || !focal.is_finite()
            || !near.is_finite()
            || near <= 0.0
            || !near.recip().is_finite()
        {
            return Err(Error::Config("invalid perspective camera".into()));
        }
        Ok(Self {
            eye,
            right,
            up: right.cross(forward),
            forward,
            focal,
            near,
        })
    }

    fn view_vector(self, v: Vec3) -> Vec3 {
        Vec3::new(v.dot(self.right), v.dot(self.up), v.dot(self.forward))
    }
}

fn finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

// Project a light sphere onto one screen axis, rounding out to whole pixels.
// The caller has already excluded spheres entirely behind the eye.
fn light_span(axis: f32, z: f64, radius: f64, focal: f64, size: usize) -> std::ops::Range<usize> {
    let axis = f64::from(axis);
    let half = size as f64 * 0.5;
    let far = z + radius;
    if z <= radius {
        // Crossing the eye plane leaves one or both ends unbounded. Use
        // the far side of the enclosing box for any remaining bound.
        if axis > radius {
            return (half + focal * (axis - radius) / far) as usize..size;
        }
        if axis < -radius {
            return 0..(half + focal * (axis + radius) / far).ceil() as usize;
        }
        return 0..size;
    }
    // The two tangent rays satisfy (axis - slope*z)² = r²*(1 + slope²).
    // Use the product of the roots for the smaller magnitude root to
    // avoid cancellation as the sphere approaches the eye plane.
    let denominator = (z - radius) * far;
    let spread = radius * (axis * axis + denominator).sqrt();
    let numerator = axis.abs() * z + spread;
    let outer = numerator / denominator;
    let inner = (axis * axis - radius * radius) / numerator;
    let (lo, hi) = if axis < 0.0 {
        (-outer, -inner)
    } else {
        (inner, outer)
    };
    let start = half + focal * lo;
    let end = half + focal * hi;
    start as usize..(end.ceil() as usize).min(size)
}

/// Instance transform. Default is the identity.
#[derive(Clone, Copy, Debug)]
pub struct Transform3d {
    /// World-space offset applied last.
    pub translation: Vec3,
    /// Radians about X, then Y, then Z, applied after scaling.
    pub rotation: Vec3,
    /// Local scale on each axis.
    pub scale: Vec3,
}

impl Default for Transform3d {
    fn default() -> Self {
        Self {
            translation: Vec3::ZERO,
            rotation: Vec3::ZERO,
            scale: Vec3::new(1.0, 1.0, 1.0),
        }
    }
}

impl Transform3d {
    // Compute the trigonometric terms once per instance.
    fn transform(self) -> impl Fn(Vec3) -> Vec3 {
        let (sx, cx) = self.rotation.x.sin_cos();
        let (sy, cy) = self.rotation.y.sin_cos();
        let (sz, cz) = self.rotation.z.sin_cos();
        move |v| {
            let x = v.x * self.scale.x;
            let y = v.y * self.scale.y;
            let z = v.z * self.scale.z;
            let (y, z) = (cx * y - sx * z, sx * y + cx * z);
            let (x, z) = (cy * x + sy * z, -sy * x + cy * z);
            Vec3::new(cz * x - sz * y, sz * x + cz * y, z) + self.translation
        }
    }
}

/// Reusable indexed triangle geometry in local coordinates.
#[derive(Clone, Debug)]
pub struct Mesh3d {
    vertices: Vec<Vec3>,
    triangles: Vec<[usize; 3]>,
}

impl Mesh3d {
    /// Indices start at zero. Use counterclockwise winding as viewed from
    /// outside for lighting. Rejects missing vertices and non-finite positions.
    pub fn new(vertices: Vec<Vec3>, triangles: Vec<[usize; 3]>) -> Result<Self> {
        if !vertices.iter().copied().all(finite)
            || triangles.iter().flatten().any(|&i| i >= vertices.len())
        {
            return Err(Error::Config("invalid mesh vertex or index".into()));
        }
        Ok(Self {
            vertices,
            triangles,
        })
    }

    /// Unit cube centered on the origin. Scale an instance to make a box.
    pub fn cube() -> Self {
        Self {
            vertices: vec![
                Vec3::new(-0.5, -0.5, -0.5),
                Vec3::new(0.5, -0.5, -0.5),
                Vec3::new(0.5, 0.5, -0.5),
                Vec3::new(-0.5, 0.5, -0.5),
                Vec3::new(-0.5, -0.5, 0.5),
                Vec3::new(0.5, -0.5, 0.5),
                Vec3::new(0.5, 0.5, 0.5),
                Vec3::new(-0.5, 0.5, 0.5),
            ],
            triangles: vec![
                [0, 2, 1],
                [0, 3, 2],
                [4, 5, 6],
                [4, 6, 7],
                [0, 4, 7],
                [0, 7, 3],
                [1, 2, 6],
                [1, 6, 5],
                [3, 7, 6],
                [3, 6, 2],
                [0, 1, 5],
                [0, 5, 4],
            ],
        }
    }
}

/// Tightly packed texels in row-major order, starting at top left.
#[derive(Debug)]
pub struct Texture3d {
    width: usize,
    height: usize,
    pixels: Texels,
}

#[derive(Debug)]
enum Texels {
    Rgb(Vec<[u8; 3]>),
    Cutout(Vec<[u8; 4]>),
}

impl Texture3d {
    /// Opaque RGB. Both dimensions must be positive and match the pixel count.
    pub fn new(width: usize, height: usize, pixels: Vec<[u8; 3]>) -> Result<Self> {
        Self::validate(width, height, pixels.len())?;
        Ok(Self {
            width,
            height,
            pixels: Texels::Rgb(pixels),
        })
    }

    /// RGBA with a binary cutout. Alpha below 128 leaves both color and
    /// depth untouched. All other texels are opaque. Dimensions must be
    /// positive and match the pixel count.
    pub fn from_rgba_cutout(width: usize, height: usize, pixels: Vec<[u8; 4]>) -> Result<Self> {
        Self::validate(width, height, pixels.len())?;
        Ok(Self {
            width,
            height,
            pixels: Texels::Cutout(pixels),
        })
    }

    fn validate(width: usize, height: usize, count: usize) -> Result<()> {
        if count == 0 || width.checked_mul(height) != Some(count) {
            return Err(Error::Config("invalid 3D texture dimensions".into()));
        }
        Ok(())
    }

    fn sample(&self, uv: Vec2) -> Color {
        let x = ((uv.x * self.width as f32) as usize).min(self.width - 1);
        let y = ((uv.y * self.height as f32) as usize).min(self.height - 1);
        self.texel(y * self.width + x)
    }

    fn texel(&self, index: usize) -> Color {
        let [r, g, b] = match &self.pixels {
            Texels::Rgb(pixels) => pixels[index],
            Texels::Cutout(pixels) => {
                let [r, g, b, alpha] = pixels[index];
                if alpha < 128 {
                    return Color::CLEAR;
                }
                [r, g, b]
            }
        };
        Color::rgb8(r, g, b)
    }
}

/// A mesh paired with UVs for each triangle corner. Adjacent faces may
/// share positions while using different texture coordinates along a seam.
pub struct UvMesh3d<'a> {
    mesh: &'a Mesh3d,
    uvs: &'a [[Vec2; 3]],
}

impl<'a> UvMesh3d<'a> {
    /// Supply one triple of finite UVs per triangle, in its original index
    /// order. (0, 0) is the top left and (1, 1) is the bottom right.
    pub fn new(mesh: &'a Mesh3d, uvs: &'a [[Vec2; 3]]) -> Result<Self> {
        if mesh.triangles.len() != uvs.len()
            || uvs
                .iter()
                .flatten()
                .any(|uv| !uv.x.is_finite() || !uv.y.is_finite())
        {
            return Err(Error::Config("invalid mesh texture coordinates".into()));
        }
        Ok(Self { mesh, uvs })
    }
}

#[derive(Clone, Copy)]
enum Projection {
    ClipNear,
    Direct,
}

// World-space limits of a fixed mesh.
#[derive(Clone, Copy)]
struct Bounds3d {
    min: Vec3,
    max: Vec3,
}

impl Bounds3d {
    fn enclosing(vertices: &[Vec3]) -> Self {
        let mut min = vertices[0];
        let mut max = min;
        for &p in &vertices[1..] {
            min = Vec3::new(min.x.min(p.x), min.y.min(p.y), min.z.min(p.z));
            max = Vec3::new(max.x.max(p.x), max.y.max(p.y), max.z.max(p.z));
        }
        Self { min, max }
    }

    // Match the vertex dot product's evaluation order, including rounding.
    fn support(self, axis: Vec3) -> f32 {
        Vec3::new(
            if axis.x < 0.0 { self.min.x } else { self.max.x },
            if axis.y < 0.0 { self.min.y } else { self.max.y },
            if axis.z < 0.0 { self.min.z } else { self.max.z },
        )
        .dot(axis)
    }

    // None only when the entire box misses the viewport.
    fn projection(self, view: &Render3d) -> Option<Projection> {
        let camera = view.camera;
        let relative = Self {
            min: self.min - camera.eye,
            max: self.max - camera.eye,
        };
        let far = relative.support(camera.forward);
        if far < camera.near {
            return None;
        }
        // Leave boxes crossing the near plane to the triangle clipper.
        let near = -relative.support(-camera.forward);
        if !far.is_finite() || !near.is_finite() || near < camera.near {
            return Some(Projection::ClipNear);
        }
        // The farthest depth gives the smallest displacement from the
        // screen center on a given side. Use the same projection as the
        // rasterizer so a boundary pixel is never rounded out of view.
        let inv_z = far.recip();
        let focal = camera.focal * (view.height as f32 * 0.5);
        let misses = |axis: Vec3, size: usize| {
            let half = size as f32 * 0.5;
            half + relative.support(axis) * inv_z * focal <= 0.0
                || (half - relative.support(-axis) * inv_z * focal) as usize >= size
        };
        if misses(camera.right, view.width) || misses(-camera.up, view.height) {
            None
        } else {
            Some(Projection::Direct)
        }
    }
}

struct Placement<'a> {
    bounds: Bounds3d,
    texture: &'a Texture3d,
}

/// Fixed placements of a textured mesh, ready for [Render3d::draw_static].
/// Stores one world-space position per vertex per instance and a bounding
/// box per instance for visibility checks. Mesh indices, UVs and textures
/// are shared. Rebuild when the placements change.
pub struct StaticBatch3d<'a> {
    layout: &'a UvMesh3d<'a>,
    positions: Vec<Vec3>,
    placements: Vec<Placement<'a>>,
}

impl<'a> StaticBatch3d<'a> {
    /// Apply the transforms once, retaining input order for depth ties.
    /// Fails if the storage cannot be reserved or a vertex becomes nonfinite.
    pub fn new(
        layout: &'a UvMesh3d<'a>,
        instances: &[(Transform3d, &'a Texture3d)],
    ) -> Result<Self> {
        let oversized = || Error::Config("oversized static batch".into());
        let vertices = &layout.mesh.vertices;
        let count = vertices
            .len()
            .checked_mul(instances.len())
            .ok_or_else(oversized)?;
        let mut batch = Self {
            layout,
            positions: Vec::new(),
            placements: Vec::new(),
        };
        if count == 0 {
            return Ok(batch);
        }
        batch
            .positions
            .try_reserve_exact(count)
            .map_err(|_| oversized())?;
        batch
            .placements
            .try_reserve_exact(instances.len())
            .map_err(|_| oversized())?;
        for &(instance, texture) in instances {
            let start = batch.positions.len();
            let transform = instance.transform();
            for &vertex in vertices {
                let position = transform(vertex);
                if !finite(position) {
                    return Err(Error::Config("nonfinite static vertex".into()));
                }
                batch.positions.push(position);
            }
            batch.placements.push(Placement {
                bounds: Bounds3d::enclosing(&batch.positions[start..]),
                texture,
            });
        }
        Ok(batch)
    }
}

#[derive(Clone, Copy)]
struct Corner {
    position: Vec3,
    uv: Vec2,
}

/// CPU color and reciprocal-depth buffers, reused across frames.
pub struct Render3d {
    /// Use one camera for all instances between clears.
    pub camera: Camera3d,
    /// World direction toward the light. Zero disables shading (default).
    /// Lit faces receive 30% ambient plus up to 70% diffuse light.
    pub light_direction: Vec3,
    width: usize,
    height: usize,
    colors: Vec<Color>,
    depth: Vec<f32>,
    view: Vec<Vec3>,
}

impl Render3d {
    /// Allocate a fixed-size viewport. Dimensions must be positive and the
    /// buffers must fit in memory.
    pub fn new(width: u32, height: u32, camera: Camera3d) -> Result<Self> {
        let invalid = || Error::Config("invalid or oversized 3D viewport".into());
        let count = width
            .checked_mul(height)
            .filter(|&n| n > 0)
            .ok_or_else(invalid)? as usize;
        let mut colors = Vec::new();
        let mut depth = Vec::new();
        colors.try_reserve_exact(count).map_err(|_| invalid())?;
        depth.try_reserve_exact(count).map_err(|_| invalid())?;
        colors.resize(count, Color::CLEAR);
        depth.resize(count, 0.0);
        Ok(Self {
            camera,
            light_direction: Vec3::ZERO,
            width: width as usize,
            height: height as usize,
            colors,
            depth,
            view: Vec::new(),
        })
    }

    /// Start a new frame with no covered pixels.
    pub fn clear(&mut self) {
        self.depth.fill(0.0);
        self.colors.fill(Color::CLEAR);
    }

    /// Row-major colors for direct framebuffer consumers. Empty pixels are clear.
    pub fn pixels(&self) -> &[Color] {
        &self.colors
    }

    /// Rasterize both sides of each face. Color is treated as opaque.
    /// The nearest surface wins, with the first draw winning exact ties.
    pub fn draw_mesh(&mut self, mesh: &Mesh3d, instance: Transform3d, color: Color) {
        let vertices = mesh.vertices.iter().copied().map(instance.transform());
        self.draw_faces(mesh, vertices, self.view_light(), |view, _, positions, light| {
            let face = (color * light).with_alpha(1.0);
            view.clip_triangle(positions, [Vec2::ZERO; 3], |_| face);
        });
    }

    /// Draw a texture with perspective-correct nearest-neighbor
    /// sampling. UVs outside the unit square clamp to the nearest edge.
    /// Shares depth testing and directional light with [Self::draw_mesh].
    pub fn draw_textured(
        &mut self,
        mesh: &UvMesh3d<'_>,
        instance: Transform3d,
        texture: &Texture3d,
    ) {
        let vertices = mesh.mesh.vertices.iter().copied().map(instance.transform());
        self.draw_textured_vertices(
            mesh,
            vertices,
            texture,
            self.view_light(),
            Projection::ClipNear,
        );
    }

    /// Draw fixed instances in order with the current camera and lighting.
    /// Skip instances whose bounds fall entirely outside the view.
    /// Depth and cutouts behave as in [Self::draw_textured].
    pub fn draw_static(&mut self, batch: &StaticBatch3d<'_>) {
        let stride = batch.layout.mesh.vertices.len();
        if stride == 0 {
            return;
        }
        let light = self.view_light();
        let instances = batch.positions.chunks_exact(stride);
        for (vertices, placement) in instances.zip(&batch.placements) {
            let Some(projection) = placement.bounds.projection(self) else {
                continue;
            };
            self.draw_textured_vertices(
                batch.layout,
                vertices.iter().copied(),
                placement.texture,
                light,
                projection,
            );
        }
    }

    fn view_light(&self) -> Vec3 {
        self.camera.view_vector(self.light_direction.normalize())
    }

    fn draw_textured_vertices(
        &mut self,
        mesh: &UvMesh3d<'_>,
        vertices: impl Iterator<Item = Vec3>,
        texture: &Texture3d,
        light: Vec3,
        projection: Projection,
    ) {
        self.draw_faces(mesh.mesh, vertices, light, |view, index, positions, light| {
            let tint = Color::rgba(light, light, light, 1.0);
            let shade = |uv| texture.sample(uv) * tint;
            let uvs = mesh.uvs[index];
            match projection {
                Projection::ClipNear => view.clip_triangle(positions, uvs, shade),
                Projection::Direct => {
                    let projected = [0, 1, 2].map(|i| Corner {
                        position: view.project(positions[i]),
                        uv: uvs[i],
                    });
                    view.rasterize(projected, shade);
                }
            }
        });
    }

    /// Draw a screen-aligned, unlit sprite centered at a world position.
    /// Size is the width and height in world units. The image stays upright
    /// on screen, uses nearest sampling and shares depth with meshes. Exact
    /// depth ties keep the first draw. Nonpositive sizes, nonfinite inputs
    /// and centers closer than the near plane are skipped.
    pub fn draw_billboard(&mut self, center: Vec3, size: Vec2, texture: &Texture3d) {
        let p = self.camera.view_vector(center - self.camera.eye);
        if !finite(p)
            || p.z < self.camera.near
            || size.x <= 0.0
            || size.y <= 0.0
            || !size.x.is_finite()
            || !size.y.is_finite()
        {
            return;
        }
        // Every pixel lies at the same camera-space depth. Project once,
        // then map pixel centers directly into the original, unclipped image.
        let scale = self.height as f64 * 0.5 * f64::from(self.camera.focal) / f64::from(p.z);
        let width = scale * f64::from(size.x);
        let height = scale * f64::from(size.y);
        let left = self.width as f64 * 0.5 + scale * f64::from(p.x) - width * 0.5;
        let top = self.height as f64 * 0.5 - scale * f64::from(p.y) - height * 0.5;
        // Half-open coverage keeps adjacent sprites from painting each other.
        let first = |edge: f64| (edge - 0.5).ceil() as usize;
        let x0 = first(left);
        let y0 = first(top);
        let x1 = first(left + width).min(self.width);
        let y1 = first(top + height).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let depth = p.z.recip();
        let du = texture.width as f64 / width;
        let dv = texture.height as f64 / height;
        for y in y0..y1 {
            let v = (((y as f64 + 0.5 - top) * dv) as usize).min(texture.height - 1);
            let row = v * texture.width;
            for x in x0..x1 {
                let index = y * self.width + x;
                if depth <= self.depth[index] {
                    continue;
                }
                let u = (((x as f64 + 0.5 - left) * du) as usize).min(texture.width - 1);
                self.write_texel(index, depth, texture.texel(row + u));
            }
        }
    }

    /// Add a radial glow to surfaces already drawn with the current camera.
    /// Uses distance in world units, without surface normals or cast shadows.
    /// The added RGB is scaled by the light's alpha and (1 - distance²/radius²)²
    /// inside the sphere. Light channels clamp to [0, 1]. Depth, coverage and
    /// subsequent draws are unaffected. Invalid inputs and nonpositive radii
    /// are ignored.
    pub fn add_point_light(&mut self, center: Vec3, radius: f32, color: Color) {
        let light = self.camera.view_vector(center - self.camera.eye);
        if !finite(light)
            || !radius.is_finite()
            || radius <= 0.0
            || ![color.r, color.g, color.b, color.a]
                .iter()
                .all(|c| c.is_finite())
            || color.a <= 0.0
        {
            return;
        }
        let color = color.saturate();
        let radius = f64::from(radius);
        let radius_sq = radius * radius;
        let light_z = f64::from(light.z);
        if light_z + radius <= 0.0 {
            return;
        }
        let half_w = self.width as f64 * 0.5;
        let half_h = self.height as f64 * 0.5;
        let focal = half_h * f64::from(self.camera.focal);
        let columns = light_span(light.x, light_z, radius, focal, self.width);
        if columns.is_empty() {
            return;
        }
        for y in light_span(-light.y, light_z, radius, focal, self.height) {
            let ray_y = (half_h - (y as f64 + 0.5)) / focal;
            for x in columns.clone() {
                let index = y * self.width + x;
                let depth = self.depth[index];
                if depth == 0.0 {
                    continue;
                }
                let z = f64::from(depth).recip();
                let dz = z - light_z;
                let dx = (x as f64 + 0.5 - half_w) / focal * z - f64::from(light.x);
                let dy = ray_y * z - f64::from(light.y);
                let distance_sq = dx * dx + dy * dy + dz * dz;
                if distance_sq < radius_sq {
                    let weight = 1.0 - distance_sq / radius_sq;
                    let gain = (weight * weight) as f32 * color.a;
                    let pixel = &mut self.colors[index];
                    pixel.r = (pixel.r + color.r * gain).min(1.0);
                    pixel.g = (pixel.g + color.g * gain).min(1.0);
                    pixel.b = (pixel.b + color.b * gain).min(1.0);
                }
            }
        }
    }

    fn draw_faces(
        &mut self,
        mesh: &Mesh3d,
        vertices: impl Iterator<Item = Vec3>,
        light: Vec3,
        mut draw: impl FnMut(&mut Self, usize, [Vec3; 3], f32),
    ) {
        let camera = self.camera;
        self.view.clear();
        self.view
            .extend(vertices.map(|p| camera.view_vector(p - camera.eye)));
        for (index, &[i, j, k]) in mesh.triangles.iter().enumerate() {
            let [a, b, c] = [self.view[i], self.view[j], self.view[k]];
            if a.z < camera.near && b.z < camera.near && c.z < camera.near {
                continue;
            }
            if !finite(a) || !finite(b) || !finite(c) {
                continue;
            }
            let mut intensity = 1.0;
            if light != Vec3::ZERO {
                // Positive view Z points forward, reversing handedness.
                let normal = (c - a).cross(b - a).normalize();
                intensity = 0.3 + 0.7 * normal.dot(light).max(0.0);
            }
            draw(self, index, [a, b, c], intensity);
        }
    }

    // Clip before the perspective divide. A single plane leaves at most a quad.
    fn clip_triangle(
        &mut self,
        positions: [Vec3; 3],
        uvs: [Vec2; 3],
        shade: impl Fn(Vec2) -> Color + Copy,
    ) {
        let near = self.camera.near;
        let vertices = [0, 1, 2].map(|i| Corner {
            position: positions[i],
            uv: uvs[i],
        });
        let mut polygon = [vertices[0]; 4];
        let mut count = 0;
        let mut prev = vertices[2];
        for p in vertices {
            if (prev.position.z < near) != (p.position.z < near) {
                // Use the same direction on shared edges to avoid cracks.
                let (lo, hi) = if prev.position.z < near {
                    (prev, p)
                } else {
                    (p, prev)
                };
                let t = (near - lo.position.z) / (hi.position.z - lo.position.z);
                let mut position = lo.position.lerp(hi.position, t);
                position.z = near;
                polygon[count] = Corner {
                    position,
                    uv: lo.uv * (1.0 - t) + hi.uv * t,
                };
                count += 1;
            }
            if p.position.z >= near {
                polygon[count] = p;
                count += 1;
            }
            prev = p;
        }
        for corner in &mut polygon[..count] {
            corner.position = self.project(corner.position);
        }
        for i in 2..count {
            self.rasterize([polygon[0], polygon[i - 1], polygon[i]], shade);
        }
    }

    fn project(&self, p: Vec3) -> Vec3 {
        let half_h = self.height as f32 * 0.5;
        let focal = self.camera.focal * half_h;
        let inv_z = p.z.recip();
        Vec3::new(
            self.width as f32 * 0.5 + p.x * inv_z * focal,
            half_h - p.y * inv_z * focal,
            inv_z,
        )
    }

    fn rasterize(&mut self, corners: [Corner; 3], shade: impl Fn(Vec2) -> Color) {
        let [a, b, c] = corners.map(|v| v.position);
        // Only visit pixel centers inside the closed projected bounds.
        // A center exactly on either edge must still reach the edge test.
        let first = |lo: f32| (f64::from(lo) - 0.5).ceil() as usize;
        let end = |hi: f32| (f64::from(hi) + 0.5) as usize;
        let left = first(a.x.min(b.x).min(c.x));
        let top = first(a.y.min(b.y).min(c.y));
        let right = end(a.x.max(b.x).max(c.x)).min(self.width);
        let bottom = end(a.y.max(b.y).max(c.y)).min(self.height);
        if left >= right || top >= bottom {
            return;
        }
        // Widen before multiplying. Cancellation near a shared edge must
        // not make a thin neighboring face cover the same pixel.
        let edge = |p: Vec3, q: Vec3| {
            let (px, py) = (f64::from(p.x), f64::from(p.y));
            let (qx, qy) = (f64::from(q.x), f64::from(q.y));
            let offset = px * qy - py * qx;
            move |x: f64, y: f64| (qx - px) * y - (qy - py) * x + offset
        };
        let wa = edge(b, c);
        let wb = edge(c, a);
        let wc = edge(a, b);
        let area = wc(c.x.into(), c.y.into());
        if area == 0.0 || !area.is_finite() {
            return;
        }
        let sign = area.signum();
        let inv_area = area.abs().recip();
        // Evaluate each edge once per row and step by its x derivative.
        let step = |p: Vec3, q: Vec3| (f64::from(p.y) - f64::from(q.y)) * sign;
        let (du, dv, dw) = (step(b, c), step(c, a), step(a, b));
        for y in top..bottom {
            let (px, py) = (left as f64 + 0.5, y as f64 + 0.5);
            let mut row = (wa(px, py) * sign, wb(px, py) * sign, wc(px, py) * sign);
            for x in left..right {
                let (u, v, w) = row;
                row = (u + du, v + dv, w + dw);
                if u < 0.0 || v < 0.0 || w < 0.0 {
                    continue;
                }
                // 1/z, unlike camera-space z, is linear in screen space.
                let u = u * f64::from(a.z);
                let v = v * f64::from(b.z);
                let w = w * f64::from(c.z);
                let sum = u + v + w;
                let depth = (sum * inv_area) as f32;
                let index = y * self.width + x;
                if depth > self.depth[index] && depth.is_finite() {
                    // Divide the UV/z plane by 1/z only for visible texels.
                    // A constant shader lets the compiler elide all UV work.
                    let [s, t, r] = corners.map(|corner| corner.uv);
                    let inv = sum.recip();
                    let interpolate = |x: f32, y: f32, z: f32| {
                        ((u * f64::from(x) + v * f64::from(y) + w * f64::from(z)) * inv) as f32
                    };
                    let color =
                        shade(Vec2::new(interpolate(s.x, t.x, r.x), interpolate(s.y, t.y, r.y)));
                    self.write_texel(index, depth, color);
                }
            }
        }
    }

    // A cutout hole must leave the existing depth intact, even when its
    // background will only be drawn later.
    fn write_texel(&mut self, index: usize, depth: f32, color: Color) {
        if color.a > 0.0 {
            self.colors[index] = color;
            self.depth[index] = depth;
        }
    }

    /// Append horizontal runs of covered pixels to the 2D draw list at (x,y).
    /// One pixel corresponds to one canvas unit. Earlier draws show through gaps.
    pub fn blit(&self, render: &mut Render, x: f32, y: f32) {
        for (line, row) in self.colors.chunks_exact(self.width).enumerate() {
            let mut start = 0;
            while start < row.len() {
                let color = row[start];
                let mut end = start + 1;
                while end < row.len() && row[end] == color {
                    end += 1;
                }
                if color.a > 0.0 {
                    render.rect(
                        x + start as f32,
                        y + line as f32,
                        (end - start) as f32,
                        1.0,
                        color,
                    );
                }
                start = end;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    fn camera() -> Camera3d {
        Camera3d::look_at(Vec3::ZERO, -Vec3::Z, Vec3::Y, FRAC_PI_2, 1.0).unwrap()
    }

    fn triangle(vertices: [Vec3; 3]) -> Mesh3d {
        Mesh3d::new(vertices.to_vec(), vec![[0, 1, 2]]).unwrap()
    }

    #[test]
    fn invalid_inputs_are_rejected() {
        for (target, fov, near) in [
            (Vec3::ZERO, 1.0, 0.1),
            (Vec3::Y, 1.0, 0.1),
            (Vec3::Z, 0.0, 0.1),
            (Vec3::Z, f32::NAN, 0.1),
            (Vec3::Z, 1.0, -1.0),
        ] {
            assert!(Camera3d::look_at(Vec3::ZERO, target, Vec3::Y, fov, near).is_err());
        }
        assert!(Render3d::new(0, 8, camera()).is_err());
        assert!(Render3d::new(u32::MAX, u32::MAX, camera()).is_err());
        assert!(Mesh3d::new(vec![Vec3::ZERO], vec![[0, 1, 2]]).is_err());
        assert!(Mesh3d::new(vec![Vec3::X * f32::INFINITY], vec![]).is_err());
    }

    #[test]
    fn uv_layout_and_texture_storage_are_checked_once() {
        let mesh = triangle([Vec3::ZERO, Vec3::X, Vec3::Y]);
        assert!(UvMesh3d::new(&mesh, &[]).is_err());
        assert!(UvMesh3d::new(&mesh, &[[Vec2::new(f32::NAN, 1.0); 3]]).is_err());
        assert!(Texture3d::new(0, 1, vec![]).is_err());
        assert!(Texture3d::new(1, 2, vec![[0; 3]]).is_err());
        assert!(Texture3d::new(usize::MAX, 2, vec![[0; 3]]).is_err());
        assert!(Texture3d::from_rgba_cutout(0, 1, vec![]).is_err());
        assert!(Texture3d::from_rgba_cutout(2, 1, vec![[0; 4]]).is_err());
        assert!(Texture3d::from_rgba_cutout(usize::MAX, 2, vec![[0; 4]]).is_err());
        let texture = Texture3d::new(2, 1, vec![[255; 3], [0; 3]]).unwrap();
        assert_eq!(texture.sample(Vec2::new(-1.0, 0.0)), Color::WHITE);
        assert_eq!(texture.sample(Vec2::new(2.0, 1.0)), Color::BLACK);
    }

    #[test]
    fn point_light_bounds_match_full_screen_at_the_eye_and_viewport_edges() {
        let mut view = Render3d::new(12, 8, camera()).unwrap();
        let texture = Texture3d::new(1, 1, vec![[0; 3]]).unwrap();
        for center in [
            Vec3::new(3.2, -2.1, -2.5),
            Vec3::new(-3.2, 2.1, -2.5),
            Vec3::new(3.1, 0.0, -1.0),
            Vec3::new(-3.1, 0.0, -1.0),
            Vec3::new(0.0, 0.0, 0.25),
        ] {
            view.clear();
            view.draw_billboard(-Vec3::Z * 1.5, Vec2::new(6.0, 6.0), &texture);
            view.add_point_light(center, 2.0, Color::WHITE);
            let mut lit = 0;
            for (i, pixel) in view.pixels().iter().enumerate() {
                let x = (i % 12) as f32 + 0.5 - 6.0;
                let y = 4.0 - ((i / 12) as f32 + 0.5);
                let delta = Vec3::new(x * 0.375, y * 0.375, -1.5) - center;
                let weight = (1.0 - delta.dot(delta) / 4.0).max(0.0);
                assert!((pixel.r - weight * weight).abs() < 1e-6);
                lit += usize::from(pixel.r > 0.0);
            }
            assert!(lit > 0);
        }
    }

    #[test]
    fn point_lights_skip_invalid_inputs_and_surfaces_outside_the_radius() {
        let mut view = Render3d::new(3, 3, camera()).unwrap();
        let texture = Texture3d::new(1, 1, vec![[0; 3]]).unwrap();
        let center = -Vec3::Z;
        view.draw_billboard(center, Vec2::new(3.0, 3.0), &texture);
        for radius in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            view.add_point_light(center, radius, Color::WHITE);
        }
        view.add_point_light(center * f32::NAN, 1.0, Color::WHITE);
        view.add_point_light(center, 1.0, Color::WHITE.with_alpha(f32::NAN));
        view.add_point_light(center * 3.0, 1.0, Color::WHITE);
        view.add_point_light(-center, 0.5, Color::WHITE);
        assert_eq!(view.pixels(), [Color::BLACK; 9]);
    }

    #[test]
    fn static_batch_handles_empty_geometry_and_no_instances() {
        let mut view = Render3d::new(4, 4, camera()).unwrap();
        let texture = Texture3d::new(1, 1, vec![[255; 3]]).unwrap();
        let empty = Mesh3d::new(vec![], vec![]).unwrap();
        let layout = UvMesh3d::new(&empty, &[]).unwrap();
        let batch = StaticBatch3d::new(&layout, &[(Transform3d::default(), &texture)]).unwrap();
        view.draw_static(&batch);
        let mesh = triangle([Vec3::ZERO, Vec3::X, Vec3::Y]);
        let layout = UvMesh3d::new(&mesh, &[[Vec2::ZERO; 3]]).unwrap();
        view.draw_static(&StaticBatch3d::new(&layout, &[]).unwrap());
        assert!(view.pixels().iter().all(|&p| p == Color::CLEAR));
    }

    #[test]
    fn triangle_bounds_include_pixel_centers_on_all_four_edges() {
        let mut view = Render3d::new(4, 4, camera()).unwrap();
        let mesh = triangle([
            Vec3::new(-0.75, 0.75, -1.0),
            Vec3::new(0.75, 0.75, -1.0),
            Vec3::new(-0.75, -0.75, -1.0),
        ]);
        view.draw_mesh(&mesh, Transform3d::default(), Color::WHITE);
        for (i, &pixel) in view.pixels().iter().enumerate() {
            let inside = i % 4 + i / 4 <= 3;
            assert_eq!(pixel, if inside { Color::WHITE } else { Color::CLEAR });
        }
    }

    #[test]
    fn static_bounds_reject_only_wholly_outside_placements() {
        let view = Render3d::new(16, 8, camera()).unwrap();
        let projection = |center: Vec3| {
            let extent = Vec3::new(0.25, 0.25, 0.25);
            Bounds3d::enclosing(&[center - extent, center + extent]).projection(&view)
        };
        assert!(projection(-Vec3::Z * 0.5).is_none());
        assert!(matches!(projection(-Vec3::Z), Some(Projection::ClipNear)));
        assert!(matches!(projection(-Vec3::Z * 1.25), Some(Projection::Direct)));
        for axis in [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y] {
            let distance = if axis.x == 0.0 { 2.0 } else { 4.0 };
            let boundary = axis * distance - Vec3::Z * 2.0;
            assert!(matches!(projection(boundary), Some(Projection::Direct)));
            assert!(projection(boundary + axis).is_none());
        }
    }

    #[test]
    fn static_culling_matches_color_and_depth_with_a_rotated_camera() {
        let mesh = Mesh3d::cube();
        let uvs = [[Vec2::ZERO, Vec2::X, Vec2::Y]; 12];
        let layout = UvMesh3d::new(&mesh, &uvs).unwrap();
        let texture = Texture3d::new(1, 1, vec![[255, 80, 30]]).unwrap();
        let eye = Vec3::new(3.0, 2.0, -1.0);
        let forward = Vec3::new(1.0, 0.0, 1.0).normalize();
        let camera = Camera3d::look_at(eye, eye + forward, Vec3::Z, FRAC_PI_2, 1.0).unwrap();
        let mut view = Render3d::new(33, 25, camera).unwrap();
        view.light_direction = Vec3::Y;
        // The first placement is behind us. The others cross the near
        // plane or straddle a viewport edge with their centers outside.
        let instances = [
            -forward,
            forward,
            forward * 3.0 + camera.right * 4.1,
            forward * 3.0 - camera.up * 3.1,
        ]
        .map(|offset| {
            (
                Transform3d {
                    translation: eye + offset,
                    scale: Vec3::new(-1.0, 1.5, 0.75),
                    rotation: Vec3::Z * 0.4,
                },
                &texture,
            )
        });
        let batch = StaticBatch3d::new(&layout, &instances).unwrap();
        for (pose, texture) in instances {
            view.draw_textured(&layout, pose, texture);
        }
        let colors = view.colors.clone();
        let depth = view.depth.clone();
        assert!(depth.iter().any(|&z| z > 0.0));
        view.clear();
        view.draw_static(&batch);
        assert_eq!(view.colors, colors);
        assert_eq!(view.depth, depth);
    }

    #[test]
    fn billboard_preserves_texels_when_clipped_and_uses_camera_axes() {
        let eye = Vec3::new(3.0, 2.0, 1.0);
        let camera = Camera3d::look_at(eye, eye + Vec3::X, Vec3::Z, FRAC_PI_2, 1.0).unwrap();
        let mut view = Render3d::new(12, 8, camera).unwrap();
        let texture = Texture3d::new(4, 4, (0..16).map(|i| [i, 0, 0]).collect()).unwrap();
        // Camera right is -Y and up is +Z. Project the center onto the
        // top left of the viewport, leaving the bottom right quarter.
        let center = eye + Vec3::new(2.0, 3.0, 2.0);
        view.draw_billboard(center, Vec2::new(4.0, 2.0), &texture);
        for (index, &pixel) in view.pixels().iter().enumerate() {
            let (x, y) = (index % 12, index / 12);
            let expected = if x < 4 && y < 2 {
                Color::rgb8((10 + y * 4 + x / 2) as u8, 0, 0)
            } else {
                Color::CLEAR
            };
            assert_eq!(pixel, expected);
        }
    }

    #[test]
    fn billboard_obeys_near_plane_size_and_pixel_center_bounds() {
        let mut view = Render3d::new(8, 8, camera()).unwrap();
        let texture = Texture3d::new(1, 1, vec![[255; 3]]).unwrap();
        let size = Vec2::new(1.0, 1.0);
        for position in [
            Vec3::Z,
            -Vec3::Z * 0.99,
            Vec3::X * f32::NAN,
            Vec3::new(8.0, 0.0, -2.0),
        ] {
            view.draw_billboard(position, size, &texture);
        }
        for invalid in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            view.draw_billboard(-Vec3::Z, Vec2::new(invalid, 1.0), &texture);
            view.draw_billboard(-Vec3::Z, Vec2::new(1.0, invalid), &texture);
        }
        assert!(view.pixels().iter().all(|&p| p == Color::CLEAR));
        view.draw_billboard(-Vec3::Z, size, &texture);
        assert_eq!(view.pixels().iter().filter(|&&p| p == Color::WHITE).count(), 16);
        view.clear();
        view.draw_billboard(-Vec3::Z * 4.0, size, &texture);
        assert_eq!(view.pixels().iter().filter(|&&p| p == Color::WHITE).count(), 1);
        assert_eq!(view.pixels()[3 * 8 + 3], Color::WHITE);
    }

    #[test]
    fn near_clip_interpolates_uvs_before_the_perspective_divide() {
        let mut view = Render3d::new(16, 16, camera()).unwrap();
        let mesh = triangle([
            Vec3::new(-2.0, -2.0, -2.0),
            Vec3::new(2.0, -2.0, -2.0),
            Vec3::Y * 2.0,
        ]);
        // The near plane cuts both sides at v=0.5. Rows 8..16 are visible.
        let uv = UvMesh3d::new(&mesh, &[[Vec2::Y, Vec2::Y, Vec2::ZERO]]).unwrap();
        let stripes = Texture3d::new(1, 8, (0..8).map(|i| [i, 0, 0]).collect()).unwrap();
        view.draw_textured(&uv, Transform3d::default(), &stripes);
        assert!(view.pixels()[..128].iter().all(|&p| p == Color::CLEAR));
        for (i, row) in view.pixels()[128..].chunks(16).enumerate() {
            let t = (i as f32 + 0.5) / 8.0;
            let texel = (8.0 / (2.0 - t)) as u8;
            assert!(row.iter().all(|&p| p == Color::rgb8(texel, 0, 0)));
        }
    }

    #[test]
    fn nonuniform_scale_precedes_rotation_and_translation() {
        let instance = Transform3d {
            translation: Vec3::X,
            rotation: Vec3::Y * FRAC_PI_2,
            scale: Vec3::new(2.0, 1.0, 3.0),
        };
        let transformed = instance.transform()(Vec3::X + Vec3::Z);
        assert!((transformed - Vec3::new(4.0, 0.0, -2.0)).len() < 1e-5);
    }

    #[test]
    fn crossing_faces_clip_at_near_before_projection() {
        let mut view = Render3d::new(16, 16, camera()).unwrap();
        let a = Vec3::new(-2.0, -2.0, -2.0);
        let b = Vec3::new(2.0, -2.0, -2.0);
        let c = Vec3::new(0.0, 2.0, 0.0);
        view.draw_mesh(&triangle([a, b, c]), Transform3d::default(), Color::WHITE);
        // Intersections at (+/-1, 0, -1) project to the left and right edges.
        assert!(view.pixels()[..128].iter().all(|&p| p == Color::CLEAR));
        assert!(view.pixels()[128..].iter().all(|&p| p == Color::WHITE));
        view.clear();
        for face in [[a, a, b], [c, Vec3::Z, Vec3::X]] {
            view.draw_mesh(&triangle(face), Transform3d::default(), Color::WHITE);
        }
        assert!(view.pixels().iter().all(|&p| p == Color::CLEAR));
    }

    #[test]
    fn narrow_side_cannot_paint_over_the_front_just_inside_a_shared_edge() {
        // A pixel from the OBJ gate model viewed at a grazing angle. In
        // single precision the two large products in the edge offset cancel.
        let eye = Vec3::new(0.01592548, 2.3, -9.999988);
        let camera = Camera3d::look_at(eye, Vec3::ZERO, Vec3::Y, 0.67, 0.1).unwrap();
        let mut view = Render3d::new(240, 180, camera).unwrap();
        let a = Vec3::new(2.0, -1.5999908, -0.37998962);
        let b = Vec3::new(1.25, a.y, a.z);
        let front = triangle([Vec3::new(a.x, 1.0, a.z), a, b]);
        let side = triangle([b, a, Vec3::new(a.x, a.y, -a.z)]);
        view.draw_mesh(&front, Transform3d::default(), Color::WHITE);
        view.draw_mesh(&side, Transform3d::default(), Color::BLACK);
        assert_eq!(view.pixels()[131 * 240 + 85], Color::WHITE);
    }

    #[test]
    fn intersecting_faces_use_reciprocal_depth_in_either_order() {
        let mut view = Render3d::new(16, 16, camera()).unwrap();
        // Both faces project to the same triangle. The slope crosses the
        // flat face at x=12 (1/z=1/3), not x=4 as linear z would predict.
        let slope = triangle([
            Vec3::new(-1.0, -1.0, -1.0),
            Vec3::new(9.0, -9.0, -9.0),
            Vec3::new(-1.0, 1.0, -1.0),
        ]);
        let flat = triangle([
            Vec3::new(-3.0, -3.0, -3.0),
            Vec3::new(3.0, -3.0, -3.0),
            Vec3::new(-3.0, 3.0, -3.0),
        ]);
        for reverse in [false, true] {
            view.clear();
            let mut layers = [(&slope, Color::WHITE), (&flat, Color::BLACK)];
            if reverse {
                layers.reverse();
            }
            for (mesh, color) in layers {
                view.draw_mesh(mesh, Transform3d::default(), color);
            }
            assert_eq!(view.pixels()[15 * 16 + 11], Color::WHITE);
            assert_eq!(view.pixels()[15 * 16 + 12], Color::BLACK);
        }
    }

    #[test]
    fn light_uses_world_normals_and_clear_resets_depth() {
        let mut view = Render3d::new(9, 9, camera()).unwrap();
        let cube = Mesh3d::cube();
        for (distance, light, expected) in [(2.0, Vec3::Z, 1.0), (4.0, -Vec3::Z, 0.3)] {
            view.clear();
            view.light_direction = light;
            let instance = Transform3d {
                translation: -Vec3::Z * distance,
                ..Transform3d::default()
            };
            view.draw_mesh(&cube, instance, Color::WHITE);
            assert_eq!(view.pixels()[40], Color::rgba(expected, expected, expected, 1.0));
        }
    }
}
