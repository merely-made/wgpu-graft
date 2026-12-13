// Copyright 2026 Mark Alan Boykin
// This Source Code Form is subject to the terms of the Mozilla Public
// License, v. 2.0. If a copy of the MPL was not distributed with this
// file, You can obtain one at https://mozilla.org/MPL/2.0/.
// SPDX-License-Identifier: MPL-2.0

//! Minimal winit + wgpu demo embedding Servo as a web renderer.
//!
//! Demonstrates GPU texture import and CPU readback paths. On Windows, the
//! Servo adapter requires DX12 for physical-GPU matching and imports ANGLE's
//! D3D11 output through a shared NT handle. Regular runs fall back to CPU
//! readback if import fails; the bounded `--smoke` gate rejects that fallback.
//!
//! Mouse, scroll, and keyboard events are forwarded directly to Servo so
//! pages are fully interactive (links, scrolling, text input).
//!
//! This is the "bare-minimum" embedding demo — no UI toolkit, no URL bar.
//! Pass URLs via the command line. The current URL is shown in the title bar.
//! For a demo with a URL bar and navigation UI, see `demo-servo-xilem`.
//!
//! Usage:
//!   cargo run -p demo-servo-winit -- https://example.com
//!   cargo run -p demo-servo-winit -- servo.org        # auto-prefixes https://
//!   cargo run -p demo-servo-winit                     # opens built-in fixture page
//!   cargo run -p demo-servo-winit -- --smoke          # bounded pixel/input/resize gate

#[cfg(any(
    all(feature = "wgpu-29", feature = "wgpu-30"),
    not(any(feature = "wgpu-29", feature = "wgpu-30"))
))]
compile_error!("demo-servo-winit requires exactly one of wgpu-29 or wgpu-30");
#[cfg(not(feature = "servo"))]
compile_error!("demo-servo-winit requires the servo feature");

#[cfg(feature = "wgpu-29")]
use wgpu_29 as wgpu;
#[cfg(all(feature = "wgpu-30", not(feature = "wgpu-29")))]
use wgpu_30 as wgpu;

use std::{
    borrow::Cow,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use demo_support::{DemoStatus, RenderPath};
use euclid::Scale;
use grafting::servo::ServoWgpuInteropAdapter;
use grafting::{HostWgpuContext, InteropBackend};
use rustls::crypto::aws_lc_rs;
use servo::{
    DevicePoint, EventLoopWaker, InputEvent, MouseButton as ServoMouseButton, MouseButtonAction,
    MouseButtonEvent, MouseLeftViewportEvent, MouseMoveEvent, RenderingContext, Servo,
    ServoBuilder, WebView, WebViewBuilder, WebViewDelegate, WheelDelta, WheelEvent, WheelMode,
};
use url::Url;
use wgpu::CurrentSurfaceTexture;
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::ModifiersState,
    window::Window,
};

mod keyutils;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    aws_lc_rs::default_provider()
        .install_default()
        .expect("failed to install rustls aws-lc provider");

    let event_loop = EventLoop::with_user_event()
        .build()
        .expect("failed to create event loop");
    let smoke = std::env::args()
        .skip(1)
        .any(|argument| argument == "--smoke");
    let raw_present_control = std::env::args()
        .skip(1)
        .any(|argument| argument == "--raw-present-control");
    if raw_present_control && !smoke {
        return Err("--raw-present-control requires the bounded --smoke mode".into());
    }
    let initial_url = if smoke {
        let fixture = demo_support::fixture_path(env!("CARGO_MANIFEST_DIR"), "smoke.html");
        Url::from_file_path(&fixture)
            .map_err(|_| format!("smoke fixture not found: {}", fixture.display()))?
    } else {
        demo_support::resolve_initial_url(env!("CARGO_MANIFEST_DIR"))?
    };
    let mut app = App::new(&event_loop, initial_url, smoke, raw_present_control);
    Ok(event_loop.run_app(&mut app)?)
}

#[cfg(unix)]
fn exit_smoke_success() -> ! {
    use std::io::Write;

    unsafe extern "C" {
        fn _exit(status: core::ffi::c_int) -> !;
    }

    let _ = std::io::stdout().flush();
    // SAFETY: the hardware receipt is complete and flushed. A normal Unix
    // process exit can race Servo's still-running C++ threads during global
    // teardown, so the bounded smoke path must not run those exit handlers.
    unsafe { _exit(0) }
}

#[cfg(not(unix))]
fn exit_smoke_success() -> ! {
    std::process::exit(0)
}

struct App {
    state: AppStage,
}

enum AppStage {
    Initial {
        initial_url: Url,
        waker: AppWaker,
        smoke: bool,
        raw_present_control: bool,
    },
    Running(AppState),
}

struct AppState {
    window: Arc<Window>,
    servo: Servo,
    webview: WebView,
    interop: ServoWgpuInteropAdapter,
    renderer: Renderer,
    gpu_import_failed: bool,
    render_status: DemoStatus,
    // Input state
    cursor_position: PhysicalPosition<f64>,
    modifiers: ModifiersState,
    scale_factor: f64,
    smoke: Option<SmokeState>,
    raw_present_control: bool,
}

impl App {
    fn new(
        event_loop: &EventLoop<WakerEvent>,
        initial_url: Url,
        smoke: bool,
        raw_present_control: bool,
    ) -> Self {
        Self {
            state: AppStage::Initial {
                initial_url,
                waker: AppWaker::new(event_loop),
                smoke,
                raw_present_control,
            },
        }
    }
}

impl ApplicationHandler<WakerEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let AppStage::Initial {
            initial_url,
            waker,
            smoke,
            raw_present_control,
        } = &self.state
        else {
            return;
        };

        let initial_size: winit::dpi::Size = if *smoke {
            SMOKE_INITIAL_SIZE.into()
        } else {
            winit::dpi::LogicalSize::new(demo_support::WINDOW_WIDTH, demo_support::WINDOW_HEIGHT)
                .into()
        };
        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("demo-servo-winit")
                        .with_inner_size(initial_size),
                )
                .expect("failed to create window"),
        );

        let renderer =
            pollster::block_on(Renderer::new(window.clone())).expect("failed to create renderer");
        let size = window.inner_size();
        let scale_factor = window.scale_factor();

        let interop =
            ServoWgpuInteropAdapter::new(renderer.device.clone(), renderer.queue.clone(), size)
                .expect("failed to create Servo interop adapter");
        let render_status = DemoStatus::new(RenderPath::GpuImport)
            .with_backend(format!("{:?}", renderer.host_backend));

        let servo = ServoBuilder::default()
            .event_loop_waker(Box::new(waker.clone()))
            .build();
        servo.setup_logging();

        let delegate = Rc::new(RedrawDelegate {
            window: window.clone(),
        });

        let webview = WebViewBuilder::new(&servo, interop.rendering_context())
            .url(initial_url.clone())
            .hidpi_scale_factor(Scale::new(scale_factor as f32))
            .delegate(delegate)
            .build();

        log_startup_diagnostics(initial_url, &renderer, &interop);
        window.request_redraw();

        self.state = AppStage::Running(AppState {
            window,
            servo,
            webview,
            interop,
            renderer,
            gpu_import_failed: false,
            render_status,
            cursor_position: PhysicalPosition::new(0.0, 0.0),
            modifiers: ModifiersState::default(),
            scale_factor,
            smoke: (*smoke).then(SmokeState::new),
            raw_present_control: *raw_present_control,
        });
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, _event: WakerEvent) {
        if let AppStage::Running(state) = &mut self.state {
            state.servo.spin_event_loop();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: winit::window::WindowId,
        event: WindowEvent,
    ) {
        let AppStage::Running(state) = &mut self.state else {
            return;
        };

        state.servo.spin_event_loop();

        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::RedrawRequested => {
                if let Err(error) = state.render_frame() {
                    eprintln!("render failed: {error}");
                    if state.smoke.is_some() {
                        eprintln!("GRAFT DEMO SMOKE FAIL: {error}");
                        std::process::exit(1);
                    }
                    event_loop.exit();
                }
            },

            WindowEvent::Resized(new_size) => {
                state.renderer.resize(new_size);
                // `webview.resize()` is the sole driver of the Servo-side resize:
                // it resizes the rendering context AND updates the webview rect +
                // document view + triggers a repaint. Do NOT also call
                // `resize_viewport()` here — pre-setting the rendering-context
                // size makes Servo's `resize_rendering_context` early-return
                // before it updates the webview rect, which pins the page to the
                // startup size and leaves unpainted margins on a larger window.
                state.webview.resize(new_size);
                // On Windows the OS runs a modal message loop during a live
                // resize-drag that defers RedrawRequested, so render synchronously
                // here to present at the new size during the drag.
                if let Err(error) = state.render_frame() {
                    eprintln!("render failed during resize: {error}");
                    if state.smoke.is_some() {
                        eprintln!("GRAFT DEMO SMOKE FAIL: {error}");
                        std::process::exit(1);
                    }
                }
                state.window.request_redraw();
            },

            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                state.scale_factor = scale_factor;
                state
                    .webview
                    .set_hidpi_scale_factor(Scale::new(scale_factor as f32));
                state.window.request_redraw();
            },

            WindowEvent::ModifiersChanged(mods) => {
                state.modifiers = mods.state();
            },

            WindowEvent::CursorMoved { position, .. } => {
                state.cursor_position = position;
                let point = DevicePoint::new(position.x as f32, position.y as f32);
                state
                    .webview
                    .notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(
                        servo::WebViewPoint::Device(point),
                    )));
            },

            WindowEvent::CursorLeft { .. } => {
                state
                    .webview
                    .notify_input_event(InputEvent::MouseLeftViewport(
                        MouseLeftViewportEvent::default(),
                    ));
            },

            WindowEvent::MouseInput {
                state: btn_state,
                button,
                ..
            } => {
                let servo_button = match button {
                    winit::event::MouseButton::Left => ServoMouseButton::Primary,
                    winit::event::MouseButton::Right => ServoMouseButton::Secondary,
                    winit::event::MouseButton::Middle => ServoMouseButton::Auxiliary,
                    _ => return,
                };
                let action = match btn_state {
                    ElementState::Pressed => MouseButtonAction::Down,
                    ElementState::Released => MouseButtonAction::Up,
                };
                let pos = state.cursor_position;
                let point = DevicePoint::new(pos.x as f32, pos.y as f32);
                state
                    .webview
                    .notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(
                        action,
                        servo_button,
                        servo::WebViewPoint::Device(point),
                    )));
            },

            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy, mode) = match delta {
                    MouseScrollDelta::LineDelta(x, y) => {
                        ((x as f64) * 38.0, (y as f64) * 38.0, WheelMode::DeltaLine)
                    },
                    MouseScrollDelta::PixelDelta(pos) => (pos.x, pos.y, WheelMode::DeltaPixel),
                };
                let pos = state.cursor_position;
                let point = DevicePoint::new(pos.x as f32, pos.y as f32);
                state
                    .webview
                    .notify_input_event(InputEvent::Wheel(WheelEvent::new(
                        WheelDelta {
                            x: dx,
                            y: dy,
                            z: 0.0,
                            mode,
                        },
                        servo::WebViewPoint::Device(point),
                        keyutils::convert_modifiers(state.modifiers),
                    )));
            },

            WindowEvent::KeyboardInput { event, .. } => {
                let kbd = keyutils::keyboard_event_from_winit(&event, state.modifiers);
                state.webview.notify_input_event(InputEvent::Keyboard(kbd));
            },

            _ => {},
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let AppStage::Running(state) = &mut self.state else {
            return;
        };
        let Some(smoke) = state.smoke.as_ref() else {
            return;
        };

        if smoke.started_at.elapsed() > Duration::from_secs(30) {
            eprintln!(
                "GRAFT DEMO SMOKE FAIL: timed out after {} imported frames",
                smoke.frames_seen
            );
            std::process::exit(1);
        }

        // Keep the bounded gate alive even when the compositor produces no
        // redraw event. The regular interactive demo retains winit's default
        // wait behavior.
        state.window.request_redraw();
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            Instant::now() + Duration::from_millis(100),
        ));
    }
}

impl AppState {
    fn render_frame(&mut self) -> Result<(), String> {
        self.webview.paint();

        if self.raw_present_control {
            // Diagnostic only: exercise the same Surfman swap without the
            // import hook. Completion does not qualify an imported frame.
            self.interop.rendering_context_handle().present();
            println!(
                "GRAFT RAW PRESENT CONTROL: swap completed without importer; no pixel/import qualification"
            );
            exit_smoke_success();
        }

        // GPU path: import the GL framebuffer directly as a wgpu texture.
        // Falls back to CPU readback if the GL driver lacks external memory extensions.
        if !self.gpu_import_failed {
            // The pinned upstream paint call draws without presenting. Invoke
            // the importing context to capture before the GL buffer swap.
            self.interop.rendering_context().present();
            // The adapter's RenderingContext imports before presenting the GL
            // swap chain. A post-paint import can read the previous buffer and
            // would also let this smoke gate miss a bypassed present hook.
            match self
                .interop
                .take_imported_texture()
                .ok_or("Servo present hook did not produce an imported frame")
            {
                Ok(imported) => {
                    self.render_status.set_frame(
                        RenderPath::GpuImport,
                        imported.size.width,
                        imported.size.height,
                    );
                    self.update_status_title();
                    let smoke_pixel = self.smoke.as_ref().map(|_| {
                        self.renderer.read_texture_pixel(
                            &imported.texture,
                            imported.size.width / 2,
                            imported.size.height / 2,
                        )
                    });
                    self.renderer.render_texture(&imported.texture)?;
                    if let Some(pixel) = smoke_pixel {
                        let pixel = pixel?;
                        if self.advance_smoke(imported.size, pixel)? {
                            exit_smoke_success();
                        }
                    }
                    return Ok(());
                },
                Err(e) => {
                    if self.smoke.is_some() {
                        return Err(format!("GPU import failed during smoke gate: {e}"));
                    }
                    eprintln!("[demo] GPU import unavailable, falling back to CPU readback: {e}");
                    self.render_status.set_fallback_error(&e);
                    self.gpu_import_failed = true;
                    // The failed import still presented and swapped buffers.
                    // Repaint the current buffer before reading the CPU frame.
                    self.webview.paint();
                },
            }
        }

        // CPU fallback: read pixels from GL, upload via write_texture.
        if let Some(image) = self.interop.rendering_context_handle().read_full_frame() {
            let (width, height) = image.dimensions();
            self.render_status
                .set_frame(RenderPath::CpuReadback, width, height);
            self.update_status_title();
            self.renderer.upload_frame(&image);
        }
        self.renderer.render_cached()
    }

    fn update_status_title(&self) {
        self.window.set_title(&format!(
            "demo-servo-winit — {}",
            self.render_status.summary()
        ));
    }

    fn advance_smoke(
        &mut self,
        frame_size: PhysicalSize<u32>,
        pixel: [u8; 4],
    ) -> Result<bool, String> {
        let Some(smoke) = self.smoke.as_mut() else {
            return Ok(false);
        };
        smoke.frames_seen += 1;
        if smoke.started_at.elapsed() > Duration::from_secs(30) {
            return Err(format!(
                "timed out after {} imported frames; last pixel={pixel:?}, size={}x{}",
                smoke.frames_seen, frame_size.width, frame_size.height
            ));
        }

        if !smoke.input_sent && pixel_near(pixel, SMOKE_INITIAL_RGBA) {
            println!(
                "GRAFT DEMO SMOKE initial pixel={pixel:?} size={}x{}",
                frame_size.width, frame_size.height
            );
            let point = DevicePoint::new(
                (frame_size.width / 2) as f32,
                (frame_size.height / 2) as f32,
            );
            self.webview
                .notify_input_event(InputEvent::MouseMove(MouseMoveEvent::new(
                    servo::WebViewPoint::Device(point),
                )));
            for action in [MouseButtonAction::Down, MouseButtonAction::Up] {
                self.webview
                    .notify_input_event(InputEvent::MouseButton(MouseButtonEvent::new(
                        action,
                        ServoMouseButton::Primary,
                        servo::WebViewPoint::Device(point),
                    )));
            }
            // A requested startup size taller than the Wayland work area may
            // make GNOME maximize the window. Clear that state before sending
            // the deterministic window-size request.
            self.window.set_maximized(false);
            let _ = self.window.request_inner_size(SMOKE_RESIZED_SIZE);
            // Wayland treats client-side window sizes as advisory. Exercise
            // the same Servo viewport resize immediately; a later OS resize
            // event repeats this with the compositor's accepted dimensions.
            self.webview.resize(SMOKE_RESIZED_SIZE);
            smoke.input_sent = true;
            self.window.request_redraw();
            return Ok(false);
        }

        if smoke.input_sent
            && frame_size == SMOKE_RESIZED_SIZE
            && pixel_near(pixel, SMOKE_CLICKED_RGBA)
        {
            println!(
                "GRAFT DEMO SMOKE PASS path=GPU-import frames={} pixel={pixel:?} size={}x{}",
                smoke.frames_seen, frame_size.width, frame_size.height
            );
            return Ok(true);
        }

        self.window.request_redraw();
        Ok(false)
    }
}

const SMOKE_INITIAL_RGBA: [u8; 4] = [23, 97, 181, 255];
const SMOKE_CLICKED_RGBA: [u8; 4] = [221, 79, 54, 255];
const SMOKE_INITIAL_SIZE: PhysicalSize<u32> = PhysicalSize::new(1024, 600);
const SMOKE_RESIZED_SIZE: PhysicalSize<u32> = PhysicalSize::new(960, 640);

struct SmokeState {
    started_at: Instant,
    frames_seen: u32,
    input_sent: bool,
}

impl SmokeState {
    fn new() -> Self {
        Self {
            started_at: Instant::now(),
            frames_seen: 0,
            input_sent: false,
        }
    }
}

fn pixel_near(actual: [u8; 4], expected: [u8; 4]) -> bool {
    actual
        .into_iter()
        .zip(expected)
        .all(|(actual, expected)| actual.abs_diff(expected) <= 18)
}

// ── Renderer ────────────────────────────────────────────────────────────────

struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    texture_bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    pipeline: wgpu::RenderPipeline,
    host_backend: InteropBackend,
    // CPU fallback: cached frame texture uploaded via write_texture.
    frame_texture: Option<wgpu::Texture>,
    frame_bind_group: Option<wgpu::BindGroup>,
    frame_size: PhysicalSize<u32>,
}

impl Renderer {
    async fn new(window: Arc<Window>) -> Result<Self, String> {
        // On Windows, force DX12 so the ANGLE D3D11 → DX12 shared-NT-handle
        // import path (`surfman_gl::windows_dx12_shared`) is exercised. The
        // lower-level Graft Vulkan importer is separate: requesting Vulkan
        // here is currently refused by the Servo adapter's DX12 LUID matcher.
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            #[cfg(target_os = "windows")]
            backends: match std::env::var("WGPU_BACKEND").as_deref() {
                Ok("vulkan") => wgpu::Backends::VULKAN,
                _ => wgpu::Backends::DX12,
            },
            #[cfg(not(target_os = "windows"))]
            backends: wgpu::Backends::all(),
            flags: wgpu::InstanceFlags::default(),
            memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
            backend_options: wgpu::BackendOptions::default(),
            display: None,
        });
        let surface = instance
            .create_surface(window.clone())
            .map_err(|error| error.to_string())?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: Some(&surface),
                #[cfg(feature = "wgpu-30")]
                apply_limit_buckets: false,
            })
            .await
            .map_err(|error| error.to_string())?;

        // Request VULKAN_EXTERNAL_MEMORY_WIN32 if the adapter supports it.
        // This is required for the ANGLE D3D11 shared-texture import path.
        // If unsupported, we fall back to the CPU readback path transparently.
        #[cfg(target_os = "windows")]
        let extra_features = adapter.features() & wgpu::Features::VULKAN_EXTERNAL_MEMORY_WIN32;
        #[cfg(not(target_os = "windows"))]
        let extra_features = wgpu::Features::empty();

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("demo-servo-winit-device"),
                required_features: extra_features,
                required_limits: wgpu::Limits {
                    // WebRender's composite shader uses up to @location(17).
                    max_inter_stage_shader_variables: 28,
                    ..wgpu::Limits::default()
                }
                .using_resolution(adapter.limits()),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                memory_hints: wgpu::MemoryHints::Performance,
                trace: wgpu::Trace::Off,
            })
            .await
            .map_err(|error| error.to_string())?;

        grafting::print_wgpu_backend(&device);

        let surface_caps = surface.get_capabilities(&adapter);
        let surface_format = surface_caps
            .formats
            .iter()
            .copied()
            .find(wgpu::TextureFormat::is_srgb)
            .unwrap_or(surface_caps.formats[0]);

        let texture_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("frame-texture-layout"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 1,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("frame-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("fullscreen-quad-shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(FULLSCREEN_QUAD_WGSL)),
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("frame-pipeline-layout"),
            bind_group_layouts: &[Some(&texture_bind_group_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("frame-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let size = window.inner_size();
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            desired_maximum_frame_latency: 2,
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            #[cfg(feature = "wgpu-30")]
            color_space: wgpu::SurfaceColorSpace::Auto,
        };
        surface.configure(&device, &config);

        let host_backend = HostWgpuContext::new(device.clone(), queue.clone()).backend;

        Ok(Self {
            surface,
            device,
            queue,
            config,
            texture_bind_group_layout,
            sampler,
            pipeline,
            host_backend,
            frame_texture: None,
            frame_bind_group: None,
            frame_size: PhysicalSize::new(0, 0),
        })
    }

    fn resize(&mut self, new_size: PhysicalSize<u32>) {
        if new_size.width == 0 || new_size.height == 0 {
            return;
        }
        self.config.width = new_size.width;
        self.config.height = new_size.height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Render a normalized GPU-imported wgpu texture.
    fn render_texture(&self, texture: &wgpu::Texture) -> Result<(), String> {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("gpu-frame-bind-group"),
            layout: &self.texture_bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.draw_fullscreen_quad(Some(&bind_group))
    }

    /// Read one texel from the normalized imported texture. This is used only
    /// by the bounded smoke gate; regular presentation stays on the GPU.
    fn read_texture_pixel(
        &self,
        texture: &wgpu::Texture,
        x: u32,
        y: u32,
    ) -> Result<[u8; 4], String> {
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("graft-demo-smoke-readback"),
            size: wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("graft-demo-smoke-readback"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT),
                    rows_per_image: Some(1),
                },
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(encoder.finish()));

        let slice = buffer.slice(..);
        let (sender, receiver) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| error.to_string())?;
        receiver
            .recv_timeout(Duration::from_secs(5))
            .map_err(|error| error.to_string())?
            .map_err(|error| error.to_string())?;
        #[cfg(feature = "wgpu-29")]
        let data = slice.get_mapped_range();
        #[cfg(feature = "wgpu-30")]
        let data = slice
            .get_mapped_range()
            .map_err(|error| error.to_string())?;
        let pixel = [data[0], data[1], data[2], data[3]];
        drop(data);
        buffer.unmap();
        Ok(pixel)
    }

    /// Upload a CPU-side RGBA image as the cached frame texture.
    fn upload_frame(&mut self, image: &image::RgbaImage) {
        let (w, h) = image.dimensions();
        let new_size = PhysicalSize::new(w, h);

        if self.frame_size != new_size {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("servo-frame-cpu"),
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });

            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cpu-frame-bind-group"),
                layout: &self.texture_bind_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.sampler),
                    },
                ],
            });

            self.frame_texture = Some(texture);
            self.frame_bind_group = Some(bind_group);
            self.frame_size = new_size;
        }

        if let Some(texture) = &self.frame_texture {
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                image.as_raw(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * w),
                    rows_per_image: Some(h),
                },
                wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    /// Render the cached CPU-uploaded frame texture.
    fn render_cached(&self) -> Result<(), String> {
        self.draw_fullscreen_quad(self.frame_bind_group.as_ref())
    }

    fn draw_fullscreen_quad(&self, bind_group: Option<&wgpu::BindGroup>) -> Result<(), String> {
        let frame = match self.surface.get_current_texture() {
            CurrentSurfaceTexture::Success(tex) | CurrentSurfaceTexture::Suboptimal(tex) => tex,
            // These are explicitly transient. This is common during the first
            // AppKit frames after LaunchServices makes the window visible.
            CurrentSurfaceTexture::Timeout | CurrentSurfaceTexture::Occluded => return Ok(()),
            other => return Err(format!("surface texture unavailable: {other:?}")),
        };
        let surface_view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("render-encoder"),
            });

        let clear_color = if bind_group.is_some() {
            wgpu::Color::BLACK
        } else {
            wgpu::Color {
                r: 0.12,
                g: 0.05,
                b: 0.05,
                a: 1.0,
            }
        };

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("render-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &surface_view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear_color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if let Some(bind_group) = bind_group {
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        #[cfg(feature = "wgpu-29")]
        frame.present();
        #[cfg(feature = "wgpu-30")]
        self.queue.present(frame);
        Ok(())
    }
}

// ── Fullscreen quad shader ──────────────────────────────────────────────────

const FULLSCREEN_QUAD_WGSL: &str = r#"
struct VertexOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> VertexOut {
    var positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -3.0),
        vec2<f32>(-1.0, 1.0),
        vec2<f32>(3.0, 1.0),
    );
    var uvs = array<vec2<f32>, 3>(
        vec2<f32>(0.0, 2.0),
        vec2<f32>(0.0, 0.0),
        vec2<f32>(2.0, 0.0),
    );
    var output: VertexOut;
    output.position = vec4<f32>(positions[index], 0.0, 1.0);
    output.uv = uvs[index];
    return output;
}

@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;

@fragment
fn fs_main(input: VertexOut) -> @location(0) vec4<f32> {
    return textureSample(source_texture, source_sampler, input.uv);
}
"#;

// ── Waker ───────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct AppWaker {
    proxy: EventLoopProxy<WakerEvent>,
}

#[derive(Debug)]
struct WakerEvent;

impl AppWaker {
    fn new(event_loop: &EventLoop<WakerEvent>) -> Self {
        Self {
            proxy: event_loop.create_proxy(),
        }
    }
}

impl EventLoopWaker for AppWaker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }

    fn wake(&self) {
        let _ = self.proxy.send_event(WakerEvent);
    }
}

// ── WebView delegate ────────────────────────────────────────────────────────

struct RedrawDelegate {
    window: Arc<Window>,
}

impl WebViewDelegate for RedrawDelegate {
    fn notify_new_frame_ready(&self, _webview: WebView) {
        self.window.request_redraw();
    }

    fn notify_url_changed(&self, _webview: WebView, url: Url) {
        self.window.set_title(&format!("demo-servo-winit — {url}"));
        println!("[servo] URL changed: {url}");
    }

    fn notify_closed(&self, _webview: WebView) {
        println!("[servo] webview closed");
    }

    fn notify_crashed(&self, _webview: WebView, reason: String, backtrace: Option<String>) {
        eprintln!("[servo] CRASH: {reason}");
        if let Some(bt) = backtrace {
            eprintln!("{bt}");
        }
    }
}

fn log_startup_diagnostics(
    initial_url: &Url,
    renderer: &Renderer,
    interop: &ServoWgpuInteropAdapter,
) {
    let capabilities = interop.importer().host().capabilities();
    println!("demo url: {initial_url}");
    println!("host backend: {:?}", renderer.host_backend);
    println!("capabilities: {capabilities:?}");
}
