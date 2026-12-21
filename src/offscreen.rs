// CPU rendering for screenshot requests when the native display is unavailable.
use super::*;
use epaint::{ImageData, Primitive};
pub fn save(mut app: App, path: PathBuf) -> ExitCode {
    let ctx = Context::default();
    kde::apply(&ctx);
    let mut atlas = ColorImage::new([1, 1], vec![Color32::WHITE]);
    let mut output = image::RgbImage::from_pixel(1180, 740, image::Rgb([255; 3]));
    for frame in 0..120 {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                vec2(1180., 740.) / ctx.zoom_factor(),
            )),
            time: Some(frame as f64 / 60.),
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            kde::apply(&ctx);
            ui.add_enabled_ui(true, |ui| {
                if app.dir.is_some() {
                    app.workspace(ui)
                } else {
                    app.welcome(ui)
                }
            });
        });
        for (id, delta) in out.textures_delta.set.drain() {
            if id != TextureId::default() {
                continue;
            }
            for delta in delta {
                let ImageData::Color(img) = delta.image;
                if let Some([x, y]) = delta.pos {
                    for j in 0..img.height() {
                        for i in 0..img.width() {
                            atlas[(x + i, y + j)] = img[(i, j)]
                        }
                    }
                } else {
                    atlas = (*img).clone()
                }
            }
        }
        out.textures_delta.clear();
        if frame != 119 {
            continue;
        }
        let to_pixels = emath::TSTransform::from_scaling(out.pixels_per_point);
        for shape in ctx.tessellate(out.shapes, out.pixels_per_point) {
            let Primitive::Mesh(mut mesh) = shape.primitive else {
                continue;
            };
            for vertex in &mut mesh.vertices {
                vertex.pos = to_pixels * vertex.pos;
            }
            for t in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize]);
                let bounds = Rect::from_points(&[a.pos, b.pos, c.pos])
                    .intersect(to_pixels * shape.clip_rect)
                    .intersect(Rect::from_min_size(Pos2::ZERO, vec2(1180., 740.)));
                let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
                let u = b.pos - a.pos;
                let v = c.pos - a.pos;
                let det = cross(u, v);
                if det.abs() < 1e-7 {
                    continue;
                }
                for y in bounds.top() as u32..bounds.bottom().ceil().max(0.) as u32 {
                    for x in bounds.left() as u32..bounds.right().ceil().max(0.) as u32 {
                        let d = pos2(x as f32 + 0.5, y as f32 + 0.5) - a.pos;
                        let s = cross(d, v) / det;
                        let r = cross(u, d) / det;
                        let w = 1. - s - r;
                        if s.min(r).min(w) < 0. {
                            continue;
                        }
                        let uv = a.uv.to_vec2() * w + b.uv.to_vec2() * s + c.uv.to_vec2() * r;
                        let tex = atlas[(
                            ((uv.x * atlas.width() as f32) as usize).min(atlas.width() - 1),
                            ((uv.y * atlas.height() as f32) as usize).min(atlas.height() - 1),
                        )];
                        let channel = |i: usize| {
                            (w * a.color[i] as f32 + s * b.color[i] as f32 + r * c.color[i] as f32)
                                * tex[i] as f32
                                / 255.
                        };
                        let dst = output.get_pixel_mut(x, y);
                        let alpha = channel(3) / 255.;
                        for k in 0..3 {
                            dst[k] = (channel(k) + dst[k] as f32 * (1. - alpha)).round() as u8
                        }
                    }
                }
            }
        }
    }
    output.save(path).unwrap();
    ExitCode::SUCCESS
}
