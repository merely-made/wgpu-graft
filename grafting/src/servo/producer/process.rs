// Copyright 2026 Mark Alan Boykin
// SPDX-License-Identifier: MPL-2.0

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::{Arc, OnceLock},
    thread::ThreadId,
};

use dpi::PhysicalSize;
use servo::{EventLoopWaker, Opts, Preferences, Servo, ServoBuilder, WebViewBuilder};
use url::Url;

use super::{
    delegate::Delegate,
    surface::{Interop, ServoSurface},
    types::{A11yFocusPolicy, ServoProducerConfig, ServoProducerError, ServoViewRequest},
};

static PROCESS_OWNER: OnceLock<ThreadId> = OnceLock::new();
thread_local! {
    static ROOT: RefCell<Option<Rc<ProcessRoot>>> = const { RefCell::new(None) };
    static INITIALIZED: Cell<bool> = const { Cell::new(false) };
}

pub(super) struct ProcessRoot {
    pub servo: Servo,
    pub config: ServoProducerConfig,
    pub views: Cell<usize>,
    generation: Cell<u64>,
    requested_transfer: crate::FrameTransfer,
    pub wake: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Clone)]
struct Waker(Arc<dyn Fn() + Send + Sync>);

impl EventLoopWaker for Waker {
    fn clone_box(&self) -> Box<dyn EventLoopWaker> {
        Box::new(self.clone())
    }
    fn wake(&self) {
        (self.0)();
    }
}

pub(super) fn spawn_error(detail: impl Into<String>) -> ServoProducerError {
    ServoProducerError::Spawn(detail.into())
}

pub(super) fn require_owner(owner: ThreadId) -> Result<(), ServoProducerError> {
    if std::thread::current().id() == owner {
        Ok(())
    } else {
        Err(spawn_error("Servo operation requires its UI thread"))
    }
}

fn select_transfer(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    transfer: crate::FrameTransfer,
) -> Result<crate::FrameTransfer, ServoProducerError> {
    #[cfg(not(target_os = "linux"))]
    let _ = (device, queue);
    #[cfg(target_os = "linux")]
    let transfer = {
        let host = crate::HostWgpuContext::new(device.clone(), queue.clone());
        // Inspect the enabled native extensions before process-global
        // Servo initialization. Recovery cannot silently lose native import.
        // SAFETY: the guard is only inspected and dropped.
        let foreign = unsafe { device.as_hal::<wgpu::wgc::api::Vulkan>() }.is_some_and(|device| {
            device
                .enabled_device_extensions()
                .contains(&c"VK_EXT_queue_family_foreign")
        });
        let foreign_import_row = cfg!(any(feature = "wgpu-30", feature = "wgpu-31"));
        if !foreign_import_row || !host.dmabuf_support || !foreign {
            if transfer == crate::FrameTransfer::GpuOnly {
                return Err(spawn_error(
                    "Servo DMA-BUF requires wgpu 30 or newer and a Vulkan host provisioned for foreign native import",
                ));
            }
            crate::FrameTransfer::CpuOnly
        } else {
            transfer
        }
    };
    Ok(transfer)
}

/// UI-thread token for rebinding a live process root after retiring all
/// its views. A successful rebind supersedes every copy of the old token.
#[derive(Clone)]
pub struct ServoRecoveryHandle {
    owner: ThreadId,
    generation: u64,
}

impl ServoRecoveryHandle {
    fn root(&self) -> Result<Rc<ProcessRoot>, ServoProducerError> {
        require_owner(self.owner)?;
        let root = ROOT
            .with(|slot| slot.borrow().clone())
            .ok_or_else(|| spawn_error("Servo process root is shut down"))?;
        self.check_generation(root.generation.get())?;
        Ok(root)
    }

    fn check_generation(&self, current: u64) -> Result<(), ServoProducerError> {
        if current != self.generation {
            return Err(spawn_error("Servo factory belongs to a retired device"));
        }
        Ok(())
    }

    fn next_generation(&self, views: usize) -> Result<u64, ServoProducerError> {
        if views != 0 {
            return Err(ServoProducerError::Busy(
                "Servo device rebind with live views".into(),
            ));
        }
        self.generation
            .checked_add(1)
            .ok_or_else(|| spawn_error("Servo device generation exhausted"))
    }

    /// Reuse the process profile and wake callback on a new host device.
    /// Release all cached frames and views first. The new factory is empty:
    /// reopening a page is an explicit host action. Keep its new recovery
    /// handle for subsequent device losses.
    ///
    /// # Errors
    /// Rejects stale handles, wrong-thread calls, a shut down root, live
    /// views, or a device incompatible with the original transfer policy.
    /// Failed attempts leave the generation unchanged.
    pub fn rebind(
        &self,
        device: wgpu::Device,
        queue: wgpu::Queue,
    ) -> Result<ServoFactory, ServoProducerError> {
        let root = self.root()?;
        let generation = self.next_generation(root.views.get())?;
        let transfer = select_transfer(&device, &queue, root.requested_transfer)?;
        root.generation.set(generation);
        Ok(ServoFactory {
            transfer,
            recovery: Self {
                owner: self.owner,
                generation,
            },
            config: root.config.clone(),
            device,
            queue,
        })
    }
}

/// Builds views on the process root it initialized or rebound.
pub struct ServoFactory {
    transfer: crate::FrameTransfer,
    recovery: ServoRecoveryHandle,
    config: ServoProducerConfig,
    device: wgpu::Device,
    queue: wgpu::Queue,
}

impl ServoFactory {
    #[must_use]
    pub fn config(&self) -> &ServoProducerConfig {
        &self.config
    }

    #[must_use]
    pub fn profile_name(&self) -> &str {
        &self.config.profile_name
    }

    #[must_use]
    pub fn profile_dir(&self) -> &std::path::Path {
        &self.config.profile_dir
    }

    #[must_use]
    pub fn a11y_focus_policy(&self) -> A11yFocusPolicy {
        self.config.a11y_focus
    }

    /// The host device and queue this factory imports onto. Frames are paired
    /// to this exact pair.
    #[must_use]
    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    #[must_use]
    pub fn queue(&self) -> &wgpu::Queue {
        &self.queue
    }

    /// Construct exactly once on the UI thread. The named profile is shared
    /// by this process's Servo views, independently of any per-node profile.
    ///
    /// # Errors
    /// Refuses an empty profile, construction off the original UI thread,
    /// and a second construction. An unprovisioned Linux host uses CPU pixels.
    pub fn new(
        config: ServoProducerConfig,
        device: wgpu::Device,
        queue: wgpu::Queue,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<Self, ServoProducerError> {
        Self::new_with_transfer(config, device, queue, wake, crate::FrameTransfer::PreferGpu)
    }

    /// Open views that cross into the host only through the selected path.
    pub fn new_with_transfer(
        config: ServoProducerConfig,
        device: wgpu::Device,
        queue: wgpu::Queue,
        wake: Arc<dyn Fn() + Send + Sync>,
        transfer: crate::FrameTransfer,
    ) -> Result<Self, ServoProducerError> {
        let requested_transfer = transfer;
        let transfer = select_transfer(&device, &queue, requested_transfer)?;
        if config.profile_name.trim().is_empty() || config.profile_dir.as_os_str().is_empty() {
            return Err(spawn_error(
                "Servo needs an explicitly named profile directory",
            ));
        }
        let owner = std::thread::current().id();
        if PROCESS_OWNER.get().is_some_and(|actual| *actual != owner) {
            return Err(spawn_error(
                "Servo must be constructed on its original UI thread",
            ));
        }
        ROOT.with(|slot| {
            if slot.borrow().is_some() || INITIALIZED.with(Cell::get) {
                return Err(spawn_error(
                    "Servo process root is already initialized; reuse its factory",
                ));
            }
            std::fs::create_dir_all(&config.profile_dir)
                .map_err(|error| spawn_error(error.to_string()))?;
            let opts = Opts {
                config_dir: Some(config.profile_dir.clone()),
                ..Opts::default()
            };
            // Record before upstream initialization: its global options cannot
            // safely be retried, even if construction unwinds.
            if PROCESS_OWNER.set(owner).is_err() {
                require_owner(*PROCESS_OWNER.get().expect("Servo owner was assigned"))?;
            }
            INITIALIZED.with(|initialized| initialized.set(true));
            if rustls::crypto::CryptoProvider::get_default().is_none() {
                // An existing process provider wins, including an install
                // racing this one. Servo's net initialization needs a default.
                let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            }
            let servo = ServoBuilder::default()
                .opts(opts)
                .preferences(Preferences {
                    accessibility_enabled: true,
                    ..Preferences::default()
                })
                .event_loop_waker(Box::new(Waker(wake.clone())))
                .build();
            *slot.borrow_mut() = Some(Rc::new(ProcessRoot {
                servo,
                config: config.clone(),
                views: Cell::new(0),
                generation: Cell::new(0),
                requested_transfer,
                wake,
            }));
            Ok(Self {
                transfer,
                recovery: ServoRecoveryHandle {
                    owner,
                    generation: 0,
                },
                config,
                device,
                queue,
            })
        })
    }

    /// Retain this before retiring a lost device. The handle owns neither
    /// device nor queue and cannot create a new process root.
    #[must_use]
    pub fn recovery_handle(&self) -> ServoRecoveryHandle {
        self.recovery.clone()
    }

    /// Open a view.
    ///
    /// # Errors
    /// Fails if the root was shut down, the call is off the UI thread, the
    /// URL is invalid, or the platform import adapter cannot be built.
    pub fn build(&self, request: &ServoViewRequest) -> Result<ServoSurface, ServoProducerError> {
        let root = self.recovery.root()?;
        if root.config != self.config {
            return Err(spawn_error(
                "Servo process configuration differs from the initialized root",
            ));
        }
        let url = Url::parse(&request.url).map_err(|error| spawn_error(error.to_string()))?;
        let size = PhysicalSize::new(request.width.max(1), request.height.max(1));
        let interop = Interop::new(&self.device, &self.queue, size, &self.config, self.transfer)?;
        let delegate = Rc::new(Delegate::new(request.url.clone(), root.wake.clone()));
        let view = WebViewBuilder::new(&root.servo, interop.rendering_context())
            .url(url)
            .delegate(delegate.clone())
            .build();
        root.views.set(root.views.get() + 1);
        Ok(ServoSurface {
            view: Some(view),
            interop: Some(interop),
            delegate,
            root,
            frame_epoch: 0,
            last_transfer: None,
            host: crate::HostWgpuContext::new(self.device.clone(), self.queue.clone()),
            pressed_keys: HashMap::new(),
        })
    }
}

/// Spin Servo's event loop on its UI thread. A no-op before construction.
///
/// # Errors
/// Fails off the process's UI thread.
pub fn pump() -> Result<(), ServoProducerError> {
    if let Some(owner) = PROCESS_OWNER.get() {
        require_owner(*owner)?;
    }
    let root = ROOT.with(|slot| slot.borrow().clone());
    if let Some(root) = root {
        root.servo.spin_event_loop();
    }
    Ok(())
}

/// Live views on the process root.
#[must_use]
pub fn active_views() -> usize {
    ROOT.with(|slot| slot.borrow().as_ref().map_or(0, |root| root.views.get()))
}

/// Drop the process root. Surfaces and cached frames must be released first.
///
/// # Errors
/// [`ServoProducerError::Busy`] while views are live; fails off the UI thread.
pub fn shutdown() -> Result<(), ServoProducerError> {
    if let Some(owner) = PROCESS_OWNER.get() {
        require_owner(*owner)?;
    }
    ROOT.with(|slot| {
        if slot
            .borrow()
            .as_ref()
            .is_some_and(|root| root.views.get() != 0)
        {
            return Err(ServoProducerError::Busy(
                "Servo shutdown with live views".into(),
            ));
        }
        let root = slot.borrow_mut().take();
        drop(root);
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovery_rejects_live_views_stale_tokens_and_wrong_thread() {
        let handle = ServoRecoveryHandle {
            owner: std::thread::current().id(),
            generation: 2,
        };
        assert!(matches!(
            handle.next_generation(1),
            Err(ServoProducerError::Busy(_))
        ));
        assert_eq!(handle.next_generation(0), Ok(3));
        assert_eq!(handle.check_generation(2), Ok(()));
        assert!(handle.check_generation(3).is_err());
        assert!(
            std::thread::spawn(move || require_owner(handle.owner).is_err())
                .join()
                .unwrap()
        );
    }
}
