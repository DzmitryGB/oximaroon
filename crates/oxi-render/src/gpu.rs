//! `vello_hybrid` backend: records each visible object into a tile-sized
//! `Scene` exactly as the CPU backend does, then rasterises it on the GPU
//! through wgpu and reads the tile back into the shared `TileBuf`.
//!
//! The Qt canvas expects premultiplied RGBA8 (`QImage::Format_RGBA8888_Premultiplied`);
//! the render target format below (`Rgba8Unorm`) holds exactly that, same as
//! `VelloCpuRenderer`'s `Pixmap`, so the readback is a straight byte copy.
//!
//! Raster images are not yet drawn: `vello_hybrid`'s current paint API only
//! takes solid colours and gradients (see its `Scene::set_paint` docs), so an
//! object's picture is skipped here while its fill/stroke still draw. Image
//! support can follow once the crate exposes a texture-backed paint.

use std::sync::{Arc, Mutex, OnceLock};

use vello_common_hybrid::kurbo::{Affine, BezPath, Rect as KRect, Stroke};
use vello_common_hybrid::peniko::color::{AlphaColor, Srgb};
use vello_common_hybrid::peniko::{
    BlendMode, ColorStop, ColorStops, Compose, Extend, Gradient, LinearGradientPosition, Mix,
    RadialGradientPosition,
};
use vello_hybrid::{
    RenderSize, RenderTargetConfig, Renderer as HybridGpu, Resources, Scene, TextureBindings,
};

use crate::{
    Alpha, Cancelled, Paint, PathObj, Renderer, Stop, TileBuf, TileRequest, Token, TILE_SIZE,
};

/// Tiles are square and `TILE_SIZE * 4` (1024) is already a multiple of wgpu's
/// 256-byte row-copy alignment, so the readback needs no row padding.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The GPU device, queue and `vello_hybrid` pipelines, shared by every
/// `VelloHybridRenderer` instance in the process (one per worker thread).
///
/// Creating a `wgpu::Device` and compiling `vello_hybrid`'s shaders is a
/// one-off cost of several hundred milliseconds; doing it once per worker
/// thread (as earlier versions of this renderer did) multiplies that cost by
/// the thread count and has every thread's driver contend for the same
/// physical GPU as if it were several independent GPUs. A single shared
/// `Device`/`Queue` and `vello_hybrid::Renderer` (behind a short-lived lock,
/// held only while encoding draw commands, not while submitting or waiting
/// for the GPU) removes both problems: the pipelines compile exactly once,
/// and submission naturally reflects there being one physical GPU to share.
struct GpuContext {
    device: wgpu::Device,
    queue: wgpu::Queue,
    inner: Mutex<GpuInner>,
}

struct GpuInner {
    gpu: HybridGpu,
    resources: Resources,
}

impl GpuContext {
    fn try_new() -> Option<Arc<Self>> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::VULKAN,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }))
        .ok()?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("oxi-render vello_hybrid device"),
            ..Default::default()
        }))
        .ok()?;
        let (gpu, resources) = HybridGpu::new(
            &device,
            &RenderTargetConfig {
                format: FORMAT,
                width: TILE_SIZE,
                height: TILE_SIZE,
            },
        );
        Some(Arc::new(Self {
            device,
            queue,
            inner: Mutex::new(GpuInner { gpu, resources }),
        }))
    }

    /// The process-wide shared context, built on first use. `OnceLock` races
    /// are resolved by the lock itself (the loser's `GpuContext` is simply
    /// dropped), so this is safe to call concurrently from every worker
    /// thread without an extra explicit lock around the whole initialisation.
    fn shared() -> Option<Arc<Self>> {
        static CTX: OnceLock<Option<Arc<GpuContext>>> = OnceLock::new();
        CTX.get_or_init(Self::try_new).clone()
    }
}

pub struct VelloHybridRenderer {
    ctx: Arc<GpuContext>,
    scene: Scene,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    readback: wgpu::Buffer,
}

impl VelloHybridRenderer {
    /// Creates its own wgpu instance/adapter/device over Vulkan. Panics if no
    /// suitable GPU is available; callers that need a graceful fallback
    /// should use [`VelloHybridRenderer::try_new`] instead.
    pub fn new() -> Self {
        Self::try_new().expect("no suitable Vulkan GPU found for the vello_hybrid backend")
    }

    /// As [`VelloHybridRenderer::new`], but returns `None` instead of
    /// panicking when no suitable GPU is available (no adapter, or the
    /// device request fails). Used by the GPU-dependent tests, and suited to
    /// a runtime fallback to the CPU backend.
    ///
    /// The device, queue and compiled pipelines are shared process-wide (see
    /// [`GpuContext`]); only this instance's render target, readback buffer
    /// and `Scene` are its own.
    pub fn try_new() -> Option<Self> {
        let ctx = GpuContext::shared()?;
        let t = TILE_SIZE as u16;
        let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("oxi-render tile target"),
            size: wgpu::Extent3d {
                width: TILE_SIZE,
                height: TILE_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let readback = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("oxi-render tile readback"),
            size: u64::from(TILE_SIZE) * u64::from(TILE_SIZE) * 4,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        Some(Self {
            ctx,
            scene: Scene::new(t, t),
            texture,
            view,
            readback,
        })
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

/// `paint` with its alpha scaled by `a` (0 to 1). Mirrors `cpu::scale_alpha`.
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

/// Set `scene`'s paint; false if the paint draws nothing (e.g. no stops).
fn apply_paint(scene: &mut Scene, paint: &Paint) -> bool {
    match paint {
        Paint::Solid(c) => {
            scene.reset_paint_transform();
            scene.set_paint(color(*c));
        }
        Paint::Linear { stops: s, .. } | Paint::Radial { stops: s, .. } if s.is_empty() => {
            return false;
        }
        Paint::Linear { stops: s, .. } | Paint::Radial { stops: s, .. } if s.len() == 1 => {
            scene.reset_paint_transform();
            scene.set_paint(color(s[0].color));
        }
        Paint::Linear {
            p0,
            p1,
            transform,
            stops: s,
        } => {
            scene.set_paint_transform(*transform);
            scene.set_paint(Gradient {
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
            scene.set_paint_transform(*transform);
            scene.set_paint(Gradient {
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

impl VelloHybridRenderer {
    fn set_paint(&mut self, paint: &Paint) -> bool {
        apply_paint(&mut self.scene, paint)
    }

    fn close_clips(&mut self, open: &mut Option<Arc<Vec<BezPath>>>) {
        if let Some(c) = open.take() {
            for _ in c.iter() {
                self.scene.pop_clip_path();
            }
        }
    }

    /// Draw one object. `base` maps world space to tile pixels. Mirrors
    /// `cpu::VelloCpuRenderer::draw`, minus raster-image painting.
    fn draw(&mut self, obj: &PathObj, base: Affine) {
        let (path, transform) = match &obj.path {
            Some(p) => (Some(p), base * obj.transform),
            None => (None, base),
        };
        self.scene.set_transform(transform);
        let rect = KRect::new(
            obj.bounds.x0 as f64,
            obj.bounds.y0 as f64,
            obj.bounds.x1 as f64,
            obj.bounds.y1 as f64,
        );
        let mut layer = false;
        let mut fade: Option<(Paint, KRect)> = None;
        match obj.alpha {
            None => {}
            Some(Alpha::Flat(a)) => {
                if a <= 0.0 {
                    return;
                }
                if obj.stroke.is_none() && obj.image.is_none() {
                    if let Some(parts) = &obj.parts {
                        for (paint, piece) in parts.iter() {
                            if let Some(paint) = paint {
                                if self.set_paint(&scale_alpha(paint, a)) {
                                    self.scene.fill_path(piece);
                                }
                            }
                        }
                    } else if let Some(fill) = &obj.fill {
                        if self.set_paint(&scale_alpha(fill, a)) {
                            match path {
                                Some(p) => self.scene.fill_path(p),
                                None => self.scene.fill_rect(&rect),
                            }
                        }
                    }
                    return;
                }
                self.scene.push_opacity_layer(a);
                layer = true;
            }
            Some(gradient) => {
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
                        self.scene.push_layer(None, None, None, None, None);
                        layer = true;
                        fade = Some((paint, local.inflate(2.0, 2.0)));
                    }
                    None => return,
                }
            }
        }
        // Raster images are skipped here (see the module doc); the object's
        // fill and stroke still draw, same as if it had none.
        if let Some(parts) = &obj.parts {
            for (paint, piece) in parts.iter() {
                if let Some(paint) = paint {
                    if self.set_paint(paint) {
                        self.scene.fill_path(piece);
                    }
                }
            }
        } else if let Some(fill) = &obj.fill {
            if self.set_paint(fill) {
                match path {
                    Some(p) => self.scene.fill_path(p),
                    None => self.scene.fill_rect(&rect),
                }
            }
        }
        if let Some(st) = &obj.stroke {
            if st.width > 0.0 && self.set_paint(&st.paint) {
                let mut k = Stroke::new(st.width)
                    .with_join(st.join)
                    .with_caps(st.cap)
                    .with_miter_limit(st.miter_limit);
                if let Some((pattern, offset)) = &st.dash {
                    k = k.with_dashes(*offset, pattern.iter().copied());
                }
                self.scene.set_stroke(k);
                match path {
                    Some(p) => self.scene.stroke_path(p),
                    None => self.scene.stroke_rect(&rect),
                }
            }
        }
        if let Some((paint, area)) = fade {
            self.scene.set_transform(transform);
            self.scene
                .set_blend_mode(BlendMode::new(Mix::Normal, Compose::DestIn));
            if apply_paint(&mut self.scene, &paint) {
                self.scene.fill_rect(&area);
            }
            self.scene.set_blend_mode(BlendMode::default());
        }
        if layer {
            self.scene.pop_layer();
        }
    }
}

impl Default for VelloHybridRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer for VelloHybridRenderer {
    fn name(&self) -> &'static str {
        "vello_hybrid"
    }

    fn render_tile(
        &mut self,
        scene: &crate::Scene,
        req: &TileRequest,
        token: &Token,
        out: &mut TileBuf,
    ) -> Result<(), Cancelled> {
        let tile = req.world_rect();
        let query = req.query_rect();
        let s = req.scale as f64;
        let ts = TILE_SIZE as f64;

        self.scene.reset();
        let base = Affine::scale(s)
            * Affine::translate((
                (req.offset.0 - tile.x0) as f64,
                (req.offset.1 - tile.y0) as f64,
            ));
        self.scene.set_transform(base);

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
                    self.scene.set_paint(white);
                    self.scene.fill_rect(&area);
                }
                Some(p) => {
                    let [r, g, b] = p.pasteboard;
                    self.scene
                        .set_paint(AlphaColor::<Srgb>::from_rgba8(r, g, b, 255));
                    self.scene.fill_rect(&area);
                    let page = KRect::new(
                        p.rect.x0 as f64,
                        p.rect.y0 as f64,
                        p.rect.x1 as f64,
                        p.rect.y1 as f64,
                    )
                    .intersect(area);
                    if page.width() > 0.0 && page.height() > 0.0 {
                        self.scene.set_paint(white);
                        self.scene.fill_rect(&page);
                    }
                }
            }
        }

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
                    self.scene.set_transform(base);
                    for path in c.iter() {
                        self.scene.push_clip_path(path);
                    }
                    open = Some(c.clone());
                }
            }
            self.draw(obj, base);
        }
        self.close_clips(&mut open);

        if token.is_cancelled() {
            return Err(Cancelled);
        }

        // Only the actual encoding into vello_hybrid's shared pipeline state
        // needs the lock: it's brief, pure CPU-side command recording. The
        // submit and the wait for the GPU to finish happen outside it, so
        // other worker threads' tiles can encode (and the GPU can execute
        // their already-submitted work) while this one is still in flight.
        let mut encoder = self
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("oxi-render tile"),
            });
        {
            let mut inner = self.ctx.inner.lock().unwrap();
            let GpuInner { gpu, resources } = &mut *inner;
            gpu.render(
                &self.scene,
                resources,
                &self.ctx.device,
                &self.ctx.queue,
                &mut encoder,
                &RenderSize {
                    width: TILE_SIZE,
                    height: TILE_SIZE,
                },
                &self.view,
                &TextureBindings::new(),
            )
            .expect("vello_hybrid render failed");
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &self.texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &self.readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(TILE_SIZE * 4),
                    rows_per_image: None,
                },
            },
            wgpu::Extent3d {
                width: TILE_SIZE,
                height: TILE_SIZE,
                depth_or_array_layers: 1,
            },
        );
        self.ctx.queue.submit(Some(encoder.finish()));

        if token.is_cancelled() {
            // The copy is already submitted; still read it back so the next
            // tile's map doesn't race a stale one, but report cancelled.
        }
        let slice = self.readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.ctx
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll failed");
        rx.recv()
            .expect("map_async callback dropped")
            .expect("failed to map tile readback buffer");
        out.rgba.copy_from_slice(&slice.get_mapped_range());
        self.readback.unmap();

        if token.is_cancelled() {
            return Err(Cancelled);
        }
        Ok(())
    }
}
