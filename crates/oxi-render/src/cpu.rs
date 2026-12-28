//! `vello_cpu` backend: records each visible object into a tile-sized
//! `RenderContext` and rasterises it into the tile buffer.

use std::sync::Arc;
use vello_cpu::color::{AlphaColor, Srgb};

use vello_cpu::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_cpu::kurbo::{Affine, BezPath, Rect as KRect, Stroke};
use vello_cpu::peniko::{
    BlendMode, ColorStop, ColorStops, Compose, Extend, Gradient, ImageSampler,
    LinearGradientPosition, Mix, RadialGradientPosition,
};
use vello_cpu::{Image, ImageSource, Pixmap, RenderContext, Resources};

use crate::{
    Alpha, Cancelled, Paint, PathObj, Renderer, Scene, ShadowSpec, Stop, TileBuf, TileRequest,
    Token, TILE_SIZE,
};

/// The most a shadow's drawing area grows past a tile on each side, in pixels. A shadow that
/// reaches further than this is cut off there (a very blurry shadow on a very zoomed view).
const MAX_SHADOW_MARGIN: u32 = 512;

pub struct VelloCpuRenderer {
    ctx: RenderContext,
    resources: Resources,
    pixmap: Pixmap,
    /// The larger area a shadowed object is drawn in, kept for the next one of the same size.
    shadow_area: Option<(u32, RenderContext)>,
}

impl VelloCpuRenderer {
    pub fn new() -> Self {
        let t = TILE_SIZE as u16;
        Self {
            ctx: RenderContext::new(t, t),
            resources: Resources::new(),
            pixmap: Pixmap::new(t, t),
            shadow_area: None,
        }
    }
}

fn color(c: [u8; 4]) -> AlphaColor<Srgb> {
    AlphaColor::<Srgb>::from_rgba8(c[0], c[1], c[2], c[3])
}

fn stops(stops: &[Stop]) -> ColorStops {
    let v: Vec<ColorStop> = stops
        .iter()
        .map(|s| ColorStop::from((s.offset, color(s.color))))
        .collect();
    ColorStops::from(v.as_slice())
}

/// `paint` with its alpha scaled by `a` (0 to 1).
fn scale_alpha(paint: &Paint, a: f32) -> Paint {
    let scale = |c: [u8; 4]| [c[0], c[1], c[2], (f32::from(c[3]) * a).round() as u8];
    let stops = |s: &[Stop]| {
        s.iter()
            .map(|st| Stop {
                offset: st.offset,
                color: scale(st.color),
            })
            .collect::<Vec<_>>()
    };
    match paint {
        Paint::Solid(c) => Paint::Solid(scale(*c)),
        Paint::Linear {
            p0,
            p1,
            transform,
            stops: s,
        } => Paint::Linear {
            p0: *p0,
            p1: *p1,
            transform: *transform,
            stops: stops(s),
        },
        Paint::Radial {
            center,
            radius,
            transform,
            stops: s,
        } => Paint::Radial {
            center: *center,
            radius: *radius,
            transform: *transform,
            stops: stops(s),
        },
    }
}

/// Set `ctx`'s paint; false if the paint draws nothing (e.g. no stops).
fn apply_paint(ctx: &mut RenderContext, paint: &Paint) -> bool {
    {
        match paint {
            Paint::Solid(c) => {
                ctx.reset_paint_transform();
                ctx.set_paint(color(*c));
            }
            Paint::Linear { stops: s, .. } | Paint::Radial { stops: s, .. } if s.is_empty() => {
                return false;
            }
            Paint::Linear { stops: s, .. } | Paint::Radial { stops: s, .. } if s.len() == 1 => {
                ctx.reset_paint_transform();
                ctx.set_paint(color(s[0].color));
            }
            Paint::Linear {
                p0,
                p1,
                transform,
                stops: s,
            } => {
                ctx.set_paint_transform(*transform);
                ctx.set_paint(Gradient {
                    kind: LinearGradientPosition {
                        start: *p0,
                        end: *p1,
                    }
                    .into(),
                    stops: stops(s),
                    extend: Extend::Pad,
                    ..Default::default()
                });
            }
            Paint::Radial {
                center,
                radius,
                transform,
                stops: s,
            } => {
                ctx.set_paint_transform(*transform);
                ctx.set_paint(Gradient {
                    kind: RadialGradientPosition {
                        start_center: *center,
                        start_radius: 0.0,
                        end_center: *center,
                        end_radius: *radius as f32,
                    }
                    .into(),
                    stops: stops(s),
                    extend: Extend::Pad,
                    ..Default::default()
                });
            }
        }
        true
    }
}

impl VelloCpuRenderer {
    fn close_clips(&mut self, open: &mut Option<Arc<Vec<BezPath>>>) {
        if let Some(c) = open.take() {
            for _ in c.iter() {
                self.ctx.pop_clip();
            }
        }
    }

    /// Draw one object without a shadow, into the tile.
    fn draw(&mut self, obj: &PathObj, base: Affine) {
        Self::draw_plain(&mut self.ctx, obj, base);
    }

    /// Draw one object with its shadow. The tile is too small to blur in: the object and its
    /// shadow are drawn into a larger area, the tile with a margin as wide as the shadow reaches
    /// and is moved, and the part that is the tile goes on top of it. That way a shadow does not
    /// stop at the edge of a tile, and one cast by an object in the next tile still comes in.
    fn draw_shadowed(&mut self, obj: &PathObj, shadow: &ShadowSpec, base: Affine, scale: f64) {
        let s = scale as f32;
        // The shadow in this tile comes from the part of the object that is a shadow's offset away
        // from it, plus what the blur gathers. So the shadow is made on an area of the tile's size
        // plus that reach, placed there: its cost does not grow with how far the shadow is thrown.
        let reach = ((shadow.reach() * s).ceil() + 2.0) as u32;
        let reach = reach.min(MAX_SHADOW_MARGIN);
        let size = TILE_SIZE + 2 * reach;
        let (dx, dy) = (f64::from(shadow.dx * s), f64::from(shadow.dy * s));
        // Where that area starts, in the tile's pixels (whole pixels, so it is drawn exactly).
        let ox = (-dx).floor() - f64::from(reach);
        let oy = (-dy).floor() - f64::from(reach);
        let source = Affine::translate((-ox, -oy)) * base;
        let mut ctx = match self.shadow_area.take() {
            Some((n, mut ctx)) if n == size => {
                ctx.reset();
                ctx
            }
            _ => RenderContext::new(size as u16, size as u16),
        };
        let mut pixmap = Pixmap::new(size as u16, size as u16);
        // The clips of a group go on the same way as in the tile.
        let clips = obj.clips.as_deref().map(Vec::as_slice).unwrap_or(&[]);
        ctx.set_transform(source);
        for path in clips {
            ctx.push_clip_path(path);
        }
        ctx.set_transform(source);
        // Only the shadow, not moved: it is moved when it is put into the tile.
        ctx.push_filter_layer(Filter::from_primitive(FilterPrimitive::DropShadowOnly {
            dx: 0.0,
            dy: 0.0,
            std_deviation: shadow.blur * 0.5 * s,
            color: color(shadow.color),
            edge_mode: EdgeMode::None,
        }));
        Self::draw_plain(&mut ctx, obj, source);
        ctx.pop_layer();
        for _ in clips {
            ctx.pop_clip();
        }
        ctx.flush();
        ctx.render(&mut pixmap, &mut self.resources);
        self.shadow_area = Some((size, ctx));
        // The shadow goes into the tile, moved by the offset.
        self.ctx.set_transform(Affine::IDENTITY);
        self.ctx
            .set_paint_transform(Affine::translate((ox + dx, oy + dy)));
        self.ctx.set_paint(Image {
            image: ImageSource::Pixmap(Arc::new(pixmap)),
            sampler: ImageSampler::default(),
        });
        let ts = f64::from(TILE_SIZE);
        self.ctx.fill_rect(&KRect::new(0.0, 0.0, ts, ts));
        self.ctx.reset_paint_transform();
        self.ctx.set_transform(base);
        // The object itself, over its shadow.
        if !shadow.only {
            for path in clips {
                self.ctx.push_clip_path(path);
            }
            Self::draw_plain(&mut self.ctx, obj, base);
            for _ in clips {
                self.ctx.pop_clip();
            }
        }
    }

    /// Draw one object without a shadow.
    fn draw_plain(ctx: &mut RenderContext, obj: &PathObj, base: Affine) {
        // Rectangles without a path are already in world space.
        let (path, transform) = match &obj.path {
            Some(p) => (Some(p), base * obj.transform),
            None => (None, base),
        };
        ctx.set_transform(transform);
        let rect = KRect::new(
            obj.bounds.x0 as f64,
            obj.bounds.y0 as f64,
            obj.bounds.x1 as f64,
            obj.bounds.y1 as f64,
        );
        // See-through objects are drawn into a layer of their own, so the whole object (fill,
        // stroke, picture) is one thing: a stroke does not show the fill beneath it. A flat
        // value is the layer's opacity. A gradient is multiplied into the layer's alpha once the
        // object is drawn (see the end of this function), which only touches the object's own
        // area, unlike a tile-sized mask.
        let mut layer = false;
        let mut fade: Option<(Paint, KRect)> = None;
        match obj.alpha {
            None => {}
            Some(Alpha::Flat(a)) => {
                if a <= 0.0 {
                    return;
                }
                if obj.stroke.is_none() && obj.image.is_none() {
                    // One thing to draw, so scaling its paint's alpha is the same as a layer
                    // with that opacity, without the layer. (Pieces of different colours do not
                    // overlap, so scaling each is the same too.)
                    if let Some(parts) = &obj.parts {
                        for (paint, piece) in parts.iter() {
                            if let Some(paint) = paint {
                                if apply_paint(ctx, &scale_alpha(paint, a)) {
                                    ctx.fill_path(piece);
                                }
                            }
                        }
                    } else if let Some(fill) = &obj.fill {
                        if apply_paint(ctx, &scale_alpha(fill, a)) {
                            match path {
                                Some(p) => ctx.fill_path(p),
                                None => ctx.fill_rect(&rect),
                            }
                        }
                    }
                    return;
                }
                ctx.push_opacity_layer(a);
                layer = true;
            }
            Some(gradient) => {
                // The object's box in its own space, which is what the gradient is laid over.
                let local = if obj.path.is_some() {
                    if obj.transform.determinant().abs() < 1e-12 || !obj.transform.is_finite() {
                        return;
                    }
                    obj.transform.inverse().transform_rect_bbox(rect)
                } else {
                    rect
                };
                match gradient.paint(false) {
                    Some(paint) => {
                        ctx.push_layer(None, None, None, None, None);
                        layer = true;
                        fade = Some((paint, local.inflate(2.0, 2.0)));
                    }
                    // Nothing to spread the gradient over (a degenerate shape): draw nothing.
                    None => return,
                }
            }
        }
        if let (Some(img), Some(p)) = (&obj.image, path) {
            // The picture is stretched over the path's box (a rectangle from the origin).
            if let Some(pixmap) = img.pixmap() {
                let b = vello_cpu::kurbo::Shape::bounding_box(p.as_ref());
                if img.width > 0 && img.height > 0 && b.width() > 0.0 && b.height() > 0.0 {
                    ctx.set_paint_transform(
                        Affine::translate((b.x0, b.y0))
                            * Affine::scale_non_uniform(
                                b.width() / f64::from(img.width),
                                b.height() / f64::from(img.height),
                            ),
                    );
                    ctx.set_paint(Image {
                        image: ImageSource::Pixmap(pixmap.clone()),
                        sampler: ImageSampler::default(),
                    });
                    ctx.fill_path(p);
                    ctx.reset_paint_transform();
                }
            }
        }
        if let Some(parts) = &obj.parts {
            for (paint, piece) in parts.iter() {
                if let Some(paint) = paint {
                    if apply_paint(ctx, paint) {
                        ctx.fill_path(piece);
                    }
                }
            }
        } else if let Some(fill) = &obj.fill {
            if apply_paint(ctx, fill) {
                match path {
                    Some(p) => ctx.fill_path(p),
                    None => ctx.fill_rect(&rect),
                }
            }
        }
        if let Some(st) = &obj.stroke {
            if st.width > 0.0 && apply_paint(ctx, &st.paint) {
                let mut k = Stroke::new(st.width)
                    .with_join(st.join)
                    .with_caps(st.cap)
                    .with_miter_limit(st.miter_limit);
                if let Some((pattern, offset)) = &st.dash {
                    k = k.with_dashes(*offset, pattern.iter().copied());
                }
                ctx.set_stroke(k);
                match path {
                    Some(p) => ctx.stroke_path(p),
                    None => ctx.stroke_rect(&rect),
                }
            }
        }
        if let Some((paint, area)) = fade {
            // Destination-in keeps what is already in the layer, scaled by the gradient's alpha
            // where the gradient is drawn (and the gradient covers the whole object).
            ctx.set_transform(transform);
            ctx.set_blend_mode(BlendMode::new(Mix::Normal, Compose::DestIn));
            if apply_paint(ctx, &paint) {
                ctx.fill_rect(&area);
            }
            ctx.set_blend_mode(BlendMode::default());
        }
        if layer {
            ctx.pop_layer();
        }
    }
}

impl Default for VelloCpuRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer for VelloCpuRenderer {
    fn name(&self) -> &'static str {
        "vello_cpu"
    }

    fn render_tile(
        &mut self,
        scene: &Scene,
        req: &TileRequest,
        token: &Token,
        out: &mut TileBuf,
    ) -> Result<(), Cancelled> {
        let tile = req.world_rect(); // output area, world space
        let query = req.query_rect(); // same area, in untranslated scene space
        let s = req.scale as f64;
        let ts = TILE_SIZE as f64;

        self.ctx.reset();
        // World -> tile pixels: shift to the tile origin, then scale.
        let base = Affine::scale(s)
            * Affine::translate((
                (req.offset.0 - tile.x0) as f64,
                (req.offset.1 - tile.y0) as f64,
            ));
        self.ctx.set_transform(base);

        // Opaque white background (skipped for overlay layers, which start transparent).
        if !req.transparent {
            let white = AlphaColor::<Srgb>::from_rgba8(255, 255, 255, 255);
            let area = KRect::new(
                query.x0 as f64,
                query.y0 as f64,
                query.x0 as f64 + ts / s,
                query.y0 as f64 + ts / s,
            );
            match req.page {
                None => {
                    self.ctx.set_paint(white);
                    self.ctx.fill_rect(&area);
                }
                Some(p) => {
                    let [r, g, b] = p.pasteboard;
                    self.ctx
                        .set_paint(AlphaColor::<Srgb>::from_rgba8(r, g, b, 255));
                    self.ctx.fill_rect(&area);
                    self.ctx.set_paint(white);
                    for k in 0..p.count.max(1) {
                        let dy = f64::from(k) * f64::from(p.step);
                        let page = KRect::new(
                            p.rect.x0 as f64,
                            p.rect.y0 as f64 + dy,
                            p.rect.x1 as f64,
                            p.rect.y1 as f64 + dy,
                        )
                        .intersect(area);
                        if page.width() > 0.0 && page.height() > 0.0 {
                            self.ctx.fill_rect(&page);
                        }
                    }
                }
            }
        }

        // Clips stay open across consecutive objects that share them (the members of one
        // clipped group), so a group of thousands of shapes sets its clip up once.
        let mut open: Option<Arc<Vec<BezPath>>> = None;
        for (i, obj) in scene.objects.iter().enumerate() {
            if i % 256 == 0 && token.is_cancelled() {
                return Err(Cancelled);
            }
            if scene.is_hidden(obj.id) || !obj.bounds.intersects(&query) {
                continue;
            }
            let same = match (&open, &obj.clips) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            if !same {
                self.close_clips(&mut open);
                if let Some(c) = &obj.clips {
                    self.ctx.set_transform(base);
                    for path in c.iter() {
                        self.ctx.push_clip_path(path);
                    }
                    open = Some(c.clone());
                }
            }
            if let Some(shadow) = &obj.shadow {
                // Its own clips are applied inside, so the tile's are put away first.
                self.close_clips(&mut open);
                self.draw_shadowed(obj, shadow, base, s);
                continue;
            }
            self.draw(obj, base);
        }
        self.close_clips(&mut open);

        // Rasterisation is the expensive step; skip it if already stale.
        if token.is_cancelled() {
            return Err(Cancelled);
        }
        self.ctx.flush();
        self.ctx.render(&mut self.pixmap, &mut self.resources);
        out.rgba.copy_from_slice(self.pixmap.data_as_u8_slice());
        Ok(())
    }
}
