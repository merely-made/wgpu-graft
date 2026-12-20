use std::{rc::Rc, sync::Arc};

use anyrender::{Paint, PaintScene, RenderContext, WindowRenderer};
use anyrender_vello::VelloWindowRenderer;
use demo_support::{DemoStatus, RenderPath};
use euclid::Scale;
use grafting::servo::ServoWgpuInteropAdapter;
use rustls::crypto::aws_lc_rs;
use servo::{
    DevicePoint, EventLoopWaker, InputEvent, MouseButton as ServoMouseButton, MouseButtonAction,
    MouseButtonEvent, MouseLeftViewportEvent, MouseMoveEvent, Servo, ServoBuilder, WebView,
    WebViewBuilder, WebViewDelegate, WheelDelta, WheelEvent, WheelMode,
};
use url::Url;
use vello::kurbo::{Affine, Rect};
use vello::peniko::{Fill, ImageBrush, ImageSampler};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{ElementState, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    keyboard::ModifiersState,
    window::Window,
};

mod keyutils;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(target_os = "windows")]
    unsafe {
        std::env::set_var("WGPU_BACKEND", "dx12");
    }

    aws_lc_rs::default_provider()
        .install_default()
        .expect("failed to install rustls aws-lc provider");

    let event_loop = EventLoop::with_user_event()
        .build()
        .expect("failed to create event loop");
    let initial_url = demo_support::resolve_initial_url(env!("CARGO_MANIFEST_DIR"))?;
    let mut app = App::new(&event_loop, initial_url);
    Ok(event_loop.run_app(&mut app)?)
}

struct App {
    state: AppStage,
}

enum AppStage {
    Initial { initial_url: Url, waker: AppWaker },
    Running(AppState),
}

struct AppState {
    window: Arc<Window>,
    servo: Servo,
    webview: WebView,
    interop: ServoWgpuInteropAdapter,
    renderer: VelloWindowRenderer,
    status: DemoStatus,
    cursor_position: PhysicalPosition<f64>,
    modifiers: ModifiersState,
}

impl App {
    fn new(event_loop: &EventLoop<WakerEvent>, initial_url: Url) -> Self {
        Self {
            state: AppStage::Initial {
                initial_url,
                waker: AppWaker::new(event_loop),
            },
        }
    }
}

impl ApplicationHandler<WakerEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        let AppStage::Initial { initial_url, waker } = &self.state else {
            return;
        };

        let window = Arc::new(
            event_loop
                .create_window(
                    Window::default_attributes()
                        .with_title("demo-servo-blitz")
                        .with_inner_size(winit::dpi::LogicalSize::new(
                            demo_support::WINDOW_WIDTH,
                            demo_support::WINDOW_HEIGHT,
                        )),
                )
                .expect("failed to create window"),
        );

        let size = window.inner_size();

        let mut renderer = VelloWindowRenderer::new();
        renderer.resume(window.clone(), size.width.max(1), size.height.max(1), || {});
        if !renderer.complete_resume() {
            panic!("vello renderer failed to become active");
        }
        let device_handle = renderer
            .current_device_handle()
            .expect("device handle after resume");
        let device = device_handle.device.clone();
        let queue = device_handle.queue.clone();

        let interop = ServoWgpuInteropAdapter::new(device, queue, size)
            .expect("failed to create Servo interop adapter");

        let servo = ServoBuilder::default()
            .event_loop_waker(Box::new(waker.clone()))
            .build();
        servo.setup_logging();

        let webview = WebViewBuilder::new(&servo, interop.rendering_context())
            .url(initial_url.clone())
            .hidpi_scale_factor(Scale::new(window.scale_factor() as f32))
            .delegate(Rc::new(RedrawDelegate {
                window: window.clone(),
            }))
            .build();

        let status = DemoStatus::new(RenderPath::GpuImport).with_backend(format!(
            "{:?} (vello)",
            device_handle.adapter.get_info().backend
        ));

        println!("[blitz] vello renderer active; Servo embedded zero-copy");
        window.request_redraw();

        self.state = AppStage::Running(AppState {
            window,
            servo,
            webview,
            interop,
            renderer,
            status,
            cursor_position: PhysicalPosition::new(0.0, 0.0),
            modifiers: ModifiersState::default(),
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
                state.render_frame();
            },

            WindowEvent::Resized(new_size) => {
                state
                    .renderer
                    .set_size(new_size.width.max(1), new_size.height.max(1));
                state.webview.resize(new_size);
                state.window.request_redraw();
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

            WindowEvent::ModifiersChanged(mods) => {
                state.modifiers = mods.state();
            },

            WindowEvent::KeyboardInput { event, .. } => {
                let kbd = keyutils::keyboard_event_from_winit(&event, state.modifiers);
                state.webview.notify_input_event(InputEvent::Keyboard(kbd));
            },

            _ => {},
        }
    }
}

impl AppState {
    fn render_frame(&mut self) {
        self.webview.paint();

        let imported = match self.interop.import_current_frame_default() {
            Ok(imported) => imported,
            Err(e) => {
                eprintln!("[blitz] GPU import failed: {e:?}");
                return;
            },
        };
        let frame_size = imported.size;
        self.status
            .set_frame(RenderPath::GpuImport, frame_size.width, frame_size.height);
        self.window
            .set_title(&format!("demo-servo-blitz — {}", self.status.summary()));

        let resource_id = match self
            .renderer
            .try_register_custom_resource(Box::new(imported.texture))
        {
            Ok(id) => id,
            Err(e) => {
                eprintln!("[blitz] register_custom_resource failed: {e:?}");
                return;
            },
        };

        let win = self.window.inner_size();
        let (w, h) = (win.width.max(1) as f64, win.height.max(1) as f64);
        let (iw, ih) = (
            frame_size.width.max(1) as f64,
            frame_size.height.max(1) as f64,
        );
        let brush_transform = Affine::scale_non_uniform(w / iw, h / ih);
        let paint = Paint::Resource(ImageBrush {
            image: resource_id,
            sampler: ImageSampler::default(),
        });

        self.renderer.render(|scene| {
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                &paint,
                Some(brush_transform),
                &Rect::new(0.0, 0.0, w, h),
            );
        });

        self.renderer.unregister_resource(resource_id);
        self.window.request_redraw();
    }
}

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

struct RedrawDelegate {
    window: Arc<Window>,
}

impl WebViewDelegate for RedrawDelegate {
    fn notify_new_frame_ready(&self, _webview: WebView) {
        self.window.request_redraw();
    }

    fn notify_url_changed(&self, _webview: WebView, url: Url) {
        println!("[servo] URL changed: {url}");
    }

    fn notify_crashed(&self, _webview: WebView, reason: String, backtrace: Option<String>) {
        eprintln!("[servo] CRASH: {reason}");
        if let Some(bt) = backtrace {
            eprintln!("{bt}");
        }
    }
}
