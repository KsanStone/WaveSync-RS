use super::FramePulse;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, DXGI_ERROR_NOT_FOUND, IDXGIFactory1, IDXGIOutput,
};
use winit::event_loop::EventLoopProxy;

#[derive(Default)]
pub(super) struct Signal {
    stopped: AtomicBool,
    pending: AtomicBool,
}

pub(super) struct Worker {
    signal: Arc<Signal>,
    pub(super) period: Duration,
    last_pulse: Instant,
}

impl Worker {
    pub(super) fn start(
        monitor: String,
        period: Duration,
        proxy: EventLoopProxy<FramePulse>,
    ) -> Self {
        let signal = Arc::new(Signal::default());
        let thread_signal = signal.clone();
        let result = thread::Builder::new()
            .name("display-vblank".into())
            .spawn(move || {
                if let Err(error) = wait_for_pulses(&monitor, &thread_signal, &proxy) {
                    log::warn!("Vblank pacing unavailable for {monitor}: {error:#}");
                }
                thread_signal.stopped.store(true, Ordering::Release);
            });
        if let Err(error) = result {
            signal.stopped.store(true, Ordering::Release);
            log::warn!("Could not start the vblank worker: {error}");
        }
        Self {
            signal,
            period,
            last_pulse: Instant::now(),
        }
    }

    pub(super) fn is_pacing(&self) -> bool {
        !self.signal.stopped.load(Ordering::Acquire) && self.last_pulse.elapsed() < self.period * 4
    }

    pub(super) fn accepts(&mut self, pulse: &FramePulse) -> bool {
        if !Arc::ptr_eq(&self.signal, &pulse.worker) {
            return false;
        }
        self.signal.pending.store(false, Ordering::Release);
        self.last_pulse = pulse.tick;
        !self.signal.stopped.load(Ordering::Acquire)
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // The old worker exits when the native wait returns. Never join it on the UI thread.
        self.signal.stopped.store(true, Ordering::Release);
    }
}

fn wait_for_pulses(
    monitor: &str,
    signal: &Arc<Signal>,
    proxy: &EventLoopProxy<FramePulse>,
) -> anyhow::Result<()> {
    let output = find_output(monitor)?.ok_or_else(|| anyhow::anyhow!("DXGI output not found"))?;
    log::debug!(target: "frame_timing", "Waiting for vblank on {monitor}");
    while !signal.stopped.load(Ordering::Acquire) {
        unsafe { output.WaitForVBlank()? };
        let tick = Instant::now();
        if !signal.stopped.load(Ordering::Acquire)
            && !signal.pending.swap(true, Ordering::AcqRel)
            && proxy
                .send_event(FramePulse {
                    worker: signal.clone(),
                    tick,
                })
                .is_err()
        {
            break;
        }
    }
    Ok(())
}

fn find_output(monitor: &str) -> windows::core::Result<Option<IDXGIOutput>> {
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1()? };
    for adapter_index in 0.. {
        let adapter = match unsafe { factory.EnumAdapters1(adapter_index) } {
            Ok(adapter) => adapter,
            Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => return Ok(None),
            Err(error) => return Err(error),
        };
        for output_index in 0.. {
            let output = match unsafe { adapter.EnumOutputs(output_index) } {
                Ok(output) => output,
                Err(error) if error.code() == DXGI_ERROR_NOT_FOUND => break,
                Err(error) => return Err(error),
            };
            let info = unsafe { output.GetDesc()? };
            let name = String::from_utf16_lossy(&info.DeviceName);
            if info.AttachedToDesktop.as_bool() && name.trim_end_matches('\0') == monitor {
                return Ok(Some(output));
            }
        }
    }
    unreachable!()
}
