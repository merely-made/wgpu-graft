// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::{collections::HashMap, rc::Rc};

use crate::TextureOrigin;
use dpi::PhysicalSize;
use servo::{
    DevicePoint, ImeEvent, InputEvent, Key, KeyState, Location, Modifiers, MouseButtonAction,
    MouseButtonEvent, MouseMoveEvent, RenderingContext, WebView, WebViewPoint, WheelDelta,
    WheelEvent, WheelMode,
};
use url::Url;

use super::{
    delegate::Delegate,
    keys::logical_key,
    process::ProcessRoot,
    types::{
        ServoCursor, ServoEvent, ServoFrame, ServoFramePayload, ServoImportedFrame, ServoKeyEvent,
        ServoModifiers, ServoMouseButton, ServoMouseEvent, ServoMouseKind, ServoProducerConfig,
        ServoProducerError,
    },
};

pub(super) enum Interop {
    #[cfg(target_os = "linux")]
    Native(crate::servo::ServoDmaBufAdapter),
    Imported(crate::servo::ServoWgpuInteropAdapter),
}

impl Interop {
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: PhysicalSize<u32>,
        config: &ServoProducerConfig,
        transfer: crate::FrameTransfer,
    ) -> Result<Self, ServoProducerError> {
        let mut options = crate::ImportOptions::default();
        options.transfer = transfer;
        #[cfg(target_os = "linux")]
        if transfer != crate::FrameTransfer::CpuOnly {
            let fallback = (transfer == crate::FrameTransfer::PreferGpu)
                .then(|| crate::HostWgpuContext::new(device.clone(), queue.clone()));
            match crate::servo::ServoDmaBufAdapter::with_fallback(device, size, fallback) {
                Ok(adapter) => return Ok(Self::Native(adapter)),
                Err(error) if transfer == crate::FrameTransfer::GpuOnly => {
                    return Err(ServoProducerError::Spawn(error.to_string()));
                },
                Err(_) => options.transfer = crate::FrameTransfer::CpuOnly,
            }
        }
        // Linux native snapshots use their own completion fence.
        if !cfg!(target_os = "linux") {
            options.diagnostic_gpu_sync = config.gpu_sync;
        }
        crate::servo::ServoWgpuInteropAdapter::new_with_options(
            device.clone(),
            queue.clone(),
            size,
            options,
        )
        .map(Self::Imported)
        .map_err(|error| ServoProducerError::Spawn(error.to_string()))
    }

    pub(super) fn rendering_context(&self) -> Rc<dyn RenderingContext> {
        match self {
            #[cfg(target_os = "linux")]
            Self::Native(adapter) => adapter.rendering_context(),
            Self::Imported(adapter) => adapter.rendering_context(),
        }
    }
}

/// One Servo view rendering offscreen onto the host device. Not `Send`: it
/// owns Servo's non-`Send` GL context, and every view sharing the process
/// root is driven from the UI thread.
pub struct ServoSurface {
    pub(super) view: Option<WebView>,
    pub(super) interop: Option<Interop>,
    pub(super) delegate: Rc<Delegate>,
    pub(super) root: Rc<ProcessRoot>,
    pub(super) frame_epoch: u64,
    pub(super) last_transfer: Option<crate::TransferPath>,
    pub(super) host: crate::HostWgpuContext,
    pub(super) pressed_keys: HashMap<u32, Key>,
}

impl Drop for ServoSurface {
    fn drop(&mut self) {
        self.delegate.deactivate_accessibility();
        if let Some(view) = &self.view {
            view.set_accessibility_active(false);
        }
        drop(self.view.take());
        self.root.servo.spin_event_loop();
        drop(self.interop.take());
        self.root.views.set(self.root.views.get() - 1);
    }
}

impl ServoSurface {
    fn view(&self) -> &WebView {
        self.view.as_ref().expect("live Servo surface has a view")
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.view()
            .resize(PhysicalSize::new(width.max(1), height.max(1)));
    }

    /// Set display density independently of page zoom and physical viewport size.
    ///
    /// # Errors
    /// Refuses non-finite or non-positive display scales.
    pub fn set_scale_factor(&mut self, factor: f32) -> Result<(), ServoProducerError> {
        self.view()
            .set_hidpi_scale_factor(euclid::Scale::new(checked_scale(factor)?));
        Ok(())
    }

    /// Hide a view without dropping its browsing context. Showing it again
    /// requests a fresh paint even when the document is idle.
    pub fn set_visible(&mut self, visible: bool) {
        if self.delegate.visible.replace(visible) == visible {
            return;
        }
        if visible {
            self.view().show();
            self.delegate.frame_ready();
        } else {
            // A completed snapshot from before hiding must not become the
            // first frame after reveal. GL owns outstanding uses until done.
            #[cfg(target_os = "linux")]
            if let Some(Interop::Native(interop)) = self.interop.as_ref() {
                interop.discard_pending_frame();
            }
            self.view().hide();
        }
    }

    /// Pump Servo and return the latest composited frame, if a new one is
    /// ready. `Ok(None)` when nothing new this tick.
    ///
    /// # Errors
    /// Import or normalization failures, and frames that disagree with their
    /// own metadata.
    #[cfg(target_os = "linux")]
    fn acquire_native_frame(
        &mut self,
        host_texture: bool,
    ) -> Result<Option<ServoFrame>, ServoProducerError> {
        use crate::servo::native_dmabuf::ReadyFrame;
        let frame_error = |e: crate::InteropError| ServoProducerError::Frame(e.to_string());
        self.root.servo.spin_event_loop();
        if !self.delegate.visible.get() {
            return Ok(None);
        }
        let Some(Interop::Native(interop)) = self.interop.as_ref() else {
            return Ok(None);
        };
        let host = host_texture.then_some(&self.host);
        let mut native = interop.poll_ready(host).map_err(frame_error)?;
        if native.is_none() {
            if interop.has_pending_frame() {
                return Ok(None);
            }
            if !self.delegate.ready.replace(false) && !self.delegate.animating.get() {
                return Ok(None);
            }
            self.view().paint();
            interop.rendering_context().present();
            native = interop.poll_ready(host).map_err(frame_error)?;
        }
        let frame = match native {
            Some(ReadyFrame::Texture(texture, path)) => return self.imported_frame(texture, path),
            Some(ReadyFrame::Native(frame)) => frame,
            None => return Ok(None),
        };
        self.last_transfer = Some(crate::TransferPath::Gpu);
        let metadata = frame.metadata();
        self.frame_epoch = metadata.generation;
        Ok(Some(ServoFrame {
            width: metadata.size.width,
            height: metadata.size.height,
            resource_epoch: metadata.generation,
            payload: ServoFramePayload::DmaBuf(frame),
        }))
    }

    /// Pump Servo and return the latest composited frame, if a new one is
    /// ready. `Ok(None)` when nothing new this tick.
    ///
    /// # Errors
    /// Import or normalization failures, and frames that disagree with their
    /// own metadata.
    pub fn acquire_frame(&mut self) -> Result<Option<ServoFrame>, ServoProducerError> {
        #[cfg(target_os = "linux")]
        if matches!(self.interop.as_ref(), Some(Interop::Native(_))) {
            return self.acquire_native_frame(false);
        }
        let frame_error = |detail: String| ServoProducerError::Frame(detail);
        self.root.servo.spin_event_loop();
        if !self.delegate.visible.get() {
            return Ok(None);
        }
        if !self.delegate.ready.replace(false) && !self.delegate.animating.get() {
            return Ok(None);
        }
        self.view().paint();
        #[allow(irrefutable_let_patterns)]
        let Some(Interop::Imported(interop)) = self.interop.as_ref() else {
            return Err(frame_error("Servo surface has no texture importer".into()));
        };
        // Upstream WebView::paint draws without presenting. Present through
        // the importing context so its hook runs before the GL buffer swap.
        interop.rendering_context().present();
        let imported = interop
            .take_imported_texture_result()
            .map_err(|error| frame_error(error.to_string()))?
            .ok_or_else(|| frame_error("Servo pre-present import produced no frame".into()))?;
        let path = interop.last_transfer_path().ok_or_else(|| {
            frame_error("pre-present import did not report its transfer path".into())
        })?;
        self.imported_frame(imported, path)
    }

    /// Producer-to-host path for the last frame returned by acquisition.
    pub fn last_transfer_path(&self) -> Option<crate::TransferPath> {
        self.last_transfer
    }

    /// Poll a ready-to-display texture on the factory's device. On Linux a
    /// failed Vulkan import in prefer-GPU mode falls back to the same completed
    /// producer snapshot. A pending frame is not replaced with stale pixels.
    pub fn acquire_host_frame(&mut self) -> Result<Option<ServoImportedFrame>, ServoProducerError> {
        #[cfg(target_os = "linux")]
        let frame = if matches!(self.interop.as_ref(), Some(Interop::Native(_))) {
            self.acquire_native_frame(true)?
        } else {
            self.acquire_frame()?
        };
        #[cfg(not(target_os = "linux"))]
        let frame = self.acquire_frame()?;
        match frame.map(|frame| frame.payload) {
            Some(ServoFramePayload::Imported(frame)) => Ok(Some(frame)),
            #[cfg(target_os = "linux")]
            Some(ServoFramePayload::DmaBuf(_)) => Err(ServoProducerError::Frame(
                "host texture acquisition returned an unimported DMA-BUF".into(),
            )),
            None => Ok(None),
        }
    }

    fn imported_frame(
        &mut self,
        imported: crate::ImportedTexture,
        path: crate::TransferPath,
    ) -> Result<Option<ServoFrame>, ServoProducerError> {
        let frame_error = ServoProducerError::Frame;
        let actual_size = imported.texture.size();
        if imported.origin != TextureOrigin::TopLeft
            || imported.format != wgpu::TextureFormat::Rgba8Unorm
            || imported.texture.format() != imported.format
            || imported.texture.dimension() != wgpu::TextureDimension::D2
            || imported.size.width == 0
            || imported.size.height == 0
            || (
                actual_size.width,
                actual_size.height,
                actual_size.depth_or_array_layers,
            ) != (imported.size.width, imported.size.height, 1)
            || !imported
                .texture
                .usage()
                .contains(wgpu::TextureUsages::TEXTURE_BINDING)
        {
            return Err(frame_error(
                "Servo import disagrees with its normalized texture metadata".into(),
            ));
        }
        self.frame_epoch = self
            .frame_epoch
            .checked_add(1)
            .ok_or_else(|| frame_error("Servo frame epoch exhausted".into()))?;
        self.last_transfer = Some(path);
        let (width, height) = (imported.size.width, imported.size.height);
        Ok(Some(ServoFrame {
            payload: ServoFramePayload::Imported(ServoImportedFrame {
                imported,
                device: self.host.device.clone(),
                queue: self.host.queue.clone(),
                resource_epoch: self.frame_epoch,
            }),
            width,
            height,
            resource_epoch: self.frame_epoch,
        }))
    }

    /// # Errors
    /// The URL does not parse.
    pub fn load_url(&mut self, url: &str) -> Result<(), ServoProducerError> {
        let url =
            Url::parse(url).map_err(|error| ServoProducerError::Navigation(error.to_string()))?;
        *self.delegate.requested_url.borrow_mut() = url.to_string();
        self.view().load(url);
        Ok(())
    }

    pub fn reload(&mut self) {
        self.view().reload();
    }

    pub fn go_back(&mut self) {
        self.view().go_back(1);
    }

    pub fn go_forward(&mut self) {
        self.view().go_forward(1);
    }

    #[must_use]
    pub fn can_go_back(&self) -> bool {
        self.view().can_go_back()
    }

    #[must_use]
    pub fn can_go_forward(&self) -> bool {
        self.view().can_go_forward()
    }

    pub fn send_mouse(&mut self, event: ServoMouseEvent) {
        self.send_mouse_with_modifiers(event, ServoModifiers::default());
    }

    /// Send the current modifier state to Servo's wheel constructor. Servo
    /// 0.9 does not accept modifiers on button or motion events.
    pub fn send_mouse_with_modifiers(&mut self, event: ServoMouseEvent, modifiers: ServoModifiers) {
        self.view()
            .notify_input_event(Self::mouse_input(event, modifiers));
    }

    pub(super) fn mouse_input(event: ServoMouseEvent, modifiers: ServoModifiers) -> InputEvent {
        let point = WebViewPoint::Device(DevicePoint::new(event.x, event.y));
        match event.kind {
            ServoMouseKind::Moved => InputEvent::MouseMove(MouseMoveEvent::new(point)),
            ServoMouseKind::Button { button, pressed } => {
                let button = match button {
                    ServoMouseButton::Left => servo::MouseButton::Primary,
                    ServoMouseButton::Middle => servo::MouseButton::Auxiliary,
                    ServoMouseButton::Right => servo::MouseButton::Secondary,
                    ServoMouseButton::Back => servo::MouseButton::Back,
                    ServoMouseButton::Forward => servo::MouseButton::Forward,
                };
                let action = if pressed {
                    MouseButtonAction::Down
                } else {
                    MouseButtonAction::Up
                };
                InputEvent::MouseButton(MouseButtonEvent::new(action, button, point))
            },
            ServoMouseKind::ScrollPixels { dx, dy } | ServoMouseKind::ScrollLines { dx, dy } => {
                let mode = if matches!(event.kind, ServoMouseKind::ScrollLines { .. }) {
                    WheelMode::DeltaLine
                } else {
                    WheelMode::DeltaPixel
                };
                InputEvent::Wheel(WheelEvent::new(
                    WheelDelta {
                        x: f64::from(dx),
                        y: f64::from(dy),
                        z: 0.0,
                        mode,
                    },
                    point,
                    modifiers.into(),
                ))
            },
        }
    }

    /// Insert a complete OS commit in the focused element without synthesizing
    /// keys. Do not send preedit strings here: each commit inserts new text.
    pub fn ime_commit_text(&mut self, text: String) {
        self.view().notify_input_event(ime_commit(text));
    }

    pub fn send_key(&mut self, event: &ServoKeyEvent) {
        let key = logical_key(event, &mut self.pressed_keys);
        self.view().notify_input_event(InputEvent::Keyboard(
            servo::KeyboardEvent::new_without_event(
                if event.pressed {
                    KeyState::Down
                } else {
                    KeyState::Up
                },
                key,
                servo::Code::Unidentified,
                Location::Standard,
                event.modifiers.into(),
                false,
                false,
            ),
        ));
    }

    pub fn set_focused(&mut self, focused: bool) {
        self.view().set_focused(focused);
    }

    /// Drain the next event in upstream callback order.
    pub fn poll_event(&mut self) -> Option<ServoEvent> {
        self.delegate.events.borrow_mut().pop_front()
    }

    pub fn poll_cursor(&mut self) -> Option<ServoCursor> {
        self.delegate.cursors.borrow_mut().pop_front()
    }

    /// Request native zoom and return the effective factor Servo reports.
    pub fn set_page_zoom(&mut self, factor: f32) -> f32 {
        self.view().set_page_zoom(factor);
        self.view().page_zoom()
    }

    /// Activate or deactivate semantic export. Activation returns the guest
    /// root tree identity as its 128-bit UUID value; callbacks are queued even
    /// if upstream invokes the delegate before this returns, so the host
    /// admits the returned root before draining them.
    ///
    /// # Errors
    /// Upstream refused activation.
    pub fn set_accessibility_active(
        &mut self,
        active: bool,
    ) -> Result<Option<u128>, ServoProducerError> {
        if !active {
            self.delegate.deactivate_accessibility();
            self.view().set_accessibility_active(false);
            return Ok(None);
        }
        self.delegate.accessibility_active.set(true);
        match self.view().set_accessibility_active(true) {
            Some(tree) => Ok(Some(tree.0.as_u128())),
            None => {
                self.delegate.deactivate_accessibility();
                Err(ServoProducerError::Unsupported(
                    "accessibility activation".into(),
                ))
            },
        }
    }

    /// Reactivate to request initial trees. Upstream has no resend API;
    /// reactivation creates a new wrapper tree id, which is returned.
    ///
    /// # Errors
    /// Upstream refused reactivation.
    pub fn request_accessibility_resync(&mut self) -> Result<u128, ServoProducerError> {
        self.set_accessibility_active(false)?;
        self.set_accessibility_active(true)?.ok_or_else(|| {
            ServoProducerError::Unsupported("accessibility resynchronization".into())
        })
    }

    /// Next accessibility update with the focus policy applied, serialized to
    /// its AccessKit serde form so hosts on another AccessKit version can
    /// deserialize it. A conversion failure retires the forest: a dropped
    /// delta would leave the host applying later deltas to the wrong tree.
    pub fn poll_accessibility_update(&mut self) -> Option<serde_json::Value> {
        let update = self
            .delegate
            .poll_projected_accessibility_update(self.root.config.a11y_focus)?;
        match serde_json::to_value(&update) {
            Ok(value) => Some(value),
            Err(error) => {
                tracing::error!(target: "grafting_servo::a11y",
                    %error, "Servo accessibility update did not serialize");
                self.delegate.deactivate_accessibility();
                None
            },
        }
    }
}

impl From<ServoModifiers> for Modifiers {
    fn from(modifiers: ServoModifiers) -> Self {
        let mut state = Self::empty();
        state.set(Self::SHIFT, modifiers.shift);
        state.set(Self::CONTROL, modifiers.ctrl);
        state.set(Self::ALT, modifiers.alt);
        state.set(Self::META, modifiers.meta);
        state
    }
}

pub(super) fn ime_commit(text: String) -> InputEvent {
    InputEvent::Ime(ImeEvent::Commit(text))
}

pub(super) fn checked_scale(factor: f32) -> Result<f32, ServoProducerError> {
    if factor.is_finite() && factor > 0.0 {
        Ok(factor)
    } else {
        Err(ServoProducerError::Config(
            "display scale must be finite and positive".into(),
        ))
    }
}
