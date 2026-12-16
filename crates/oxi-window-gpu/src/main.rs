//! M0 GPU spike: a bare test window via winit + wgpu, with no connection to
//! the document model, tile cache or Qt shell. The only question this answers
//! is whether the wgpu stack (instance -> adapter -> device -> surface ->
//! shader pipeline -> present) works end to end on the target machines, on
//! the Vulkan backend Linux uses by default.
//!
//! It draws a single triangle each frame (clear + one draw call, through a
//! real WGSL shader compiled by naga), which exercises shader compilation and
//! the present path without depending on any renderer code.
//!
//! Usage: oxi-window-gpu [--script [SECS]]
//!
//! Interactive: Esc or close the window to quit, printing the adapter info
//! and frame-time report first.
//! `--script` renders for SECS seconds (default 5), prints the report and
//! exits non-zero if adapter/device creation or presentation failed.

use std::sync::Arc;
use std::time::{Duration, Instant};

use wgpu::{
    Backends, Color, CommandEncoderDescriptor, CompositeAlphaMode, Device, DeviceDescriptor,
    Instance, InstanceDescriptor, LoadOp, Operations, PresentMode, Queue,
    RenderPassColorAttachment, RenderPassDescriptor, RenderPipeline, RequestAdapterOptions,
    StoreOp, Surface, SurfaceConfiguration, TextureUsages, TextureViewDescriptor,
};
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

const FRAME: Duration = Duration::from_micros(16_667);

const SHADER: &str = r#"
@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    var p = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 0.6),
        vec2<f32>(-0.6, -0.6),
        vec2<f32>(0.6, -0.6),
    );
    return vec4<f32>(p[i], 0.0, 1.0);
}

@fragment
fn fs_main() -> @location(0) vec4<f32> {
    return vec4<f32>(0.85, 0.35, 0.2, 1.0);
}
"#;

fn str_arg(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .map(|i| args.get(i + 1).cloned().unwrap_or_default())
}

struct Gpu {
    surface: Surface<'static>,
    device: Device,
    queue: Queue,
    config: SurfaceConfiguration,
    pipeline: RenderPipeline,
}

impl Gpu {
    fn new(window: Arc<Window>) -> Self {
        // Vulkan is the backend this project targets on Linux; restrict to it
        // explicitly so a silent fallback to GL doesn't hide a real problem.
        let instance = Instance::new(InstanceDescriptor {
            backends: Backends::VULKAN,
            ..Default::default()
        });
        let surface = instance
            .create_surface(window.clone())
            .expect("create wgpu surface");
        let adapter = pollster::block_on(instance.request_adapter(&RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .expect("no suitable Vulkan adapter found");

        let info = adapter.get_info();
        println!(
            "adapter: {} ({:?}, backend {:?}, driver {})",
            info.name, info.device_type, info.backend, info.driver
        );

        let (device, queue) = pollster::block_on(adapter.request_device(
            &DeviceDescriptor {
                label: Some("oxi-window-gpu device"),
                ..Default::default()
            },
            None,
        ))
        .expect("request_device failed");

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let config = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: PresentMode::Fifo,
            alpha_mode: CompositeAlphaMode::Auto,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("triangle"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("triangle layout"),
            bind_group_layouts: &[],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("triangle pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: config.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        Self {
            surface,
            device,
            queue,
            config,
            pipeline,
        }
    }

    fn resize(&mut self, w: u32, h: u32) {
        self.config.width = w.max(1);
        self.config.height = h.max(1);
        self.surface.configure(&self.device, &self.config);
    }

    /// Clears to a dark grey and draws the triangle. Returns the time spent
    /// from acquiring the frame to submitting the command buffer, i.e. the
    /// GPU-facing part of the UI-thread block.
    fn draw(&mut self) -> Result<Duration, wgpu::SurfaceError> {
        let t0 = Instant::now();
        let frame = self.surface.get_current_texture()?;
        let view = frame.texture.create_view(&TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("frame"),
            });
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("clear+triangle"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(Color {
                            r: 0.08,
                            g: 0.08,
                            b: 0.09,
                            a: 1.0,
                        }),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(Some(encoder.finish()));
        let elapsed = t0.elapsed();
        frame.present();
        Ok(elapsed)
    }
}

#[derive(Default)]
struct Metrics {
    frame_ms: Vec<f64>,
}

impl Metrics {
    fn report(&self, adapter_ok: bool) -> bool {
        if !adapter_ok || self.frame_ms.is_empty() {
            println!("GPU spike: FAILED (no adapter/device, or no frame presented)");
            return false;
        }
        let mut s = self.frame_ms.clone();
        s.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let avg = s.iter().sum::<f64>() / s.len() as f64;
        let p99 = s[((s.len() - 1) as f64 * 0.99) as usize];
        println!(
            "GPU spike: {} frames presented, avg {:.3} ms, p99 {:.3} ms, max {:.3} ms",
            s.len(),
            avg,
            p99,
            s.last().copied().unwrap_or(0.0)
        );
        true
    }
}

struct App {
    script_secs: Option<f64>,
    window: Option<Arc<Window>>,
    gpu: Option<Gpu>,
    started: Instant,
    next_frame: Instant,
    m: Metrics,
    adapter_ok: bool,
    passed: bool,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let window = Arc::new(
            el.create_window(
                Window::default_attributes()
                    .with_title("oximaroon — GPU spike (M0)")
                    .with_inner_size(PhysicalSize::new(1280, 720)),
            )
            .expect("create window"),
        );
        self.gpu = Some(Gpu::new(window.clone()));
        self.adapter_ok = true;
        self.window = Some(window);
        let now = Instant::now();
        self.started = now;
        self.next_frame = now;
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed
                    && event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                el.exit()
            }
            WindowEvent::Resized(size) => {
                if let Some(gpu) = self.gpu.as_mut() {
                    gpu.resize(size.width, size.height);
                }
            }
            WindowEvent::RedrawRequested => {
                let Some(gpu) = self.gpu.as_mut() else {
                    return;
                };
                match gpu.draw() {
                    Ok(elapsed) => self.m.frame_ms.push(elapsed.as_secs_f64() * 1000.0),
                    Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                        if let Some(window) = &self.window {
                            let s = window.inner_size();
                            gpu.resize(s.width, s.height);
                        }
                    }
                    Err(e) => eprintln!("surface error: {e:?}"),
                }
                if let Some(total) = self.script_secs {
                    if self.started.elapsed().as_secs_f64() > total {
                        el.exit();
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.next_frame {
            self.next_frame += FRAME;
            if self.next_frame < now {
                self.next_frame = now + FRAME;
            }
            if let Some(window) = &self.window {
                window.request_redraw();
            }
        }
        if let Some(total) = self.script_secs {
            if self.started.elapsed().as_secs_f64() > total + 3.0 {
                eprintln!("watchdog: no redraw completed the script; exiting");
                el.exit();
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.next_frame));
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.passed = self.m.report(self.adapter_ok);
    }
}

fn main() {
    let mut app = App {
        script_secs: str_arg("--script").map(|v| v.parse().unwrap_or(5.0)),
        window: None,
        gpu: None,
        started: Instant::now(),
        next_frame: Instant::now(),
        m: Metrics::default(),
        adapter_ok: false,
        passed: true,
    };
    let el = EventLoop::new().expect("event loop");
    el.run_app(&mut app).expect("run");
    if app.script_secs.is_some() && !app.passed {
        std::process::exit(1);
    }
}
