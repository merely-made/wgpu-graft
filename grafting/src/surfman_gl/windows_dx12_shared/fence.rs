use std::{
    cell::Cell,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    sync::{OnceLock, mpsc},
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{GENERIC_ALL, HANDLE},
        Graphics::{
            Direct3D11::{
                ID3D11Device, ID3D11Device5, ID3D11DeviceContext4, ID3D11Fence, ID3D11Texture2D,
            },
            Direct3D12::{D3D12_FENCE_FLAG_SHARED, ID3D12CommandQueue, ID3D12Device, ID3D12Fence},
        },
    },
    core::Interface,
};

use crate::{InteropError, wgpu};

pub(super) struct SlotFence {
    consumer_context: ID3D12CommandQueue,
    consumer: ID3D12Fence,
    producer_context: ID3D11DeviceContext4,
    producer: ID3D11Fence,
    submitted: Cell<u64>,
    retirement: &'static mpsc::Sender<Retirement>,
}

impl SlotFence {
    pub(super) fn new(
        d3d11: &ID3D11Device,
        d3d12: &ID3D12Device,
        queue: &ID3D12CommandQueue,
    ) -> Result<Self, InteropError> {
        let retirement = retirement_worker()?;
        unsafe {
            let producer_context = d3d11
                .GetImmediateContext()
                .and_then(|context| context.cast::<ID3D11DeviceContext4>())
                .map_err(|err| dx("get ANGLE ID3D11DeviceContext4", err))?;
            let consumer = d3d12
                .CreateFence::<ID3D12Fence>(0, D3D12_FENCE_FLAG_SHARED)
                .map_err(|err| dx("create ANGLE shared fence", err))?;
            let handle = d3d12
                .CreateSharedHandle(&consumer, None, GENERIC_ALL.0, None)
                .map_err(|err| dx("export ANGLE shared fence", err))?;
            let handle = OwnedHandle::from_raw_handle(handle.0);
            let device = d3d11
                .cast::<ID3D11Device5>()
                .map_err(|err| dx("get ANGLE ID3D11Device5", err))?;
            let mut producer = None;
            device
                .OpenSharedFence(HANDLE(handle.as_raw_handle()), &mut producer)
                .map_err(|err| dx("ANGLE OpenSharedFence", err))?;
            Ok(Self {
                consumer_context: queue.clone(),
                consumer,
                producer_context,
                producer: producer
                    .ok_or(InteropError::InvalidFrame("ANGLE returned no shared fence"))?,
                submitted: Cell::new(0),
                retirement,
            })
        }
    }

    pub(super) fn available(&self) -> Result<bool, InteropError> {
        let completed = unsafe { self.consumer.GetCompletedValue() };
        if completed == u64::MAX {
            return Err(InteropError::Dx12(
                "ANGLE shared fence reports device removal".into(),
            ));
        }
        Ok(completed >= self.submitted.get())
    }

    pub(super) fn begin_producer(&self) -> Result<(u64, u64), InteropError> {
        let previous = self.submitted.get();
        let (produced, consumed) = next_pair(previous)?;
        if previous != 0 {
            unsafe { self.producer_context.Wait(&self.producer, previous) }
                .map_err(|err| dx("ANGLE D3D11 wait for previous allocation use", err))?;
        }
        Ok((produced, consumed))
    }

    pub(super) fn signal_producer(&self, produced: u64) -> Result<(), InteropError> {
        unsafe {
            self.producer_context
                .Signal(&self.producer, produced)
                .map_err(|err| dx("ANGLE D3D11 signal after GL flush", err))?;
            self.producer_context.Flush();
        }
        self.submitted.set(produced);
        Ok(())
    }

    pub(super) fn wait_consumer(&self, produced: u64) -> Result<(), InteropError> {
        unsafe { self.consumer_context.Wait(&self.consumer, produced) }
            .map_err(|err| dx("host DX12 wait for ANGLE blit", err))
    }

    pub(super) fn signal_consumer(&self, consumed: u64) -> Result<(), InteropError> {
        unsafe { self.consumer_context.Signal(&self.consumer, consumed) }
            .map_err(|err| dx("host DX12 signal after ANGLE source read", err))?;
        self.submitted.set(consumed);
        Ok(())
    }

    pub(super) fn retire(&self, source: &ID3D11Texture2D, alias: &wgpu::Texture) {
        if !matches!(self.available(), Ok(false)) {
            return;
        }
        let job = Retirement {
            completion: self.consumer.clone(),
            value: self.submitted.get(),
            _source: source.clone(),
            _alias: alias.clone(),
            _producer: self.producer.clone(),
            _queue: self.consumer_context.clone(),
        };
        if let Err(disconnected) = self.retirement.send(job) {
            std::mem::forget(disconnected.0);
        }
    }
}

struct Retirement {
    completion: ID3D12Fence,
    value: u64,
    _source: ID3D11Texture2D,
    _alias: wgpu::Texture,
    _producer: ID3D11Fence,
    _queue: ID3D12CommandQueue,
}

fn retirement_worker() -> Result<&'static mpsc::Sender<Retirement>, InteropError> {
    static WORKER: OnceLock<Result<mpsc::Sender<Retirement>, String>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (sender, receiver) = mpsc::channel::<Retirement>();
            std::thread::Builder::new()
                .name("graft-angle-retirement".into())
                .spawn(move || {
                    let mut pending = Vec::<Retirement>::new();
                    loop {
                        if pending.is_empty() {
                            match receiver.recv() {
                                Ok(job) => pending.push(job),
                                Err(_) => break,
                            }
                        } else if let Ok(job) = receiver.recv_timeout(Duration::from_millis(4)) {
                            pending.push(job);
                        }
                        pending.retain(
                            |job| unsafe { job.completion.GetCompletedValue() } < job.value,
                        );
                    }
                })
                .map_err(|err| format!("start ANGLE retirement worker: {err}"))?;
            Ok(sender)
        })
        .as_ref()
        .map_err(|err| InteropError::Dx12(err.clone()))
}

fn next_pair(previous: u64) -> Result<(u64, u64), InteropError> {
    let produced = previous.checked_add((previous & 1) + 1);
    let pair =
        produced.and_then(|produced| produced.checked_add(1).map(|consumed| (produced, consumed)));
    pair.ok_or(InteropError::InvalidFrame(
        "ANGLE shared fence timeline exhausted",
    ))
}

fn dx(operation: &str, error: windows::core::Error) -> InteropError {
    InteropError::Dx12(format!("{operation}: {error}"))
}

#[test]
fn angle_fence_pairs_advance_after_reads_and_abandonment() {
    assert_eq!(next_pair(0).unwrap(), (1, 2));
    assert_eq!(next_pair(1).unwrap(), (3, 4));
    assert_eq!(next_pair(2).unwrap(), (3, 4));
    assert_eq!(
        next_pair(u64::MAX - 3).unwrap(),
        (u64::MAX - 2, u64::MAX - 1)
    );
    assert!(next_pair(u64::MAX - 2).is_err());
    assert!(next_pair(u64::MAX - 1).is_err());
}
