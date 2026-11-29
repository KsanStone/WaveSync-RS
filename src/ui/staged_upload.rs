use egui_wgpu::wgpu;
use std::sync::Mutex;

/// Shared by egui's paint callbacks for uploads that precede the main render pass.
pub(crate) struct StagedUploads(Mutex<UploadState>);

struct UploadState {
    belt: wgpu::util::StagingBelt,
    encoder: Option<wgpu::CommandEncoder>,
}

impl StagedUploads {
    pub(crate) fn new(device: &wgpu::Device) -> Self {
        Self(Mutex::new(UploadState {
            belt: wgpu::util::StagingBelt::new(device.clone(), 1024 * 1024),
            encoder: None,
        }))
    }

    pub(crate) fn begin(&self, device: &wgpu::Device) {
        let mut state = self.0.lock().unwrap();
        assert!(state.encoder.is_none());
        state.encoder = Some(
            device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("visualizer staging uploads"),
            }),
        );
    }

    pub(crate) fn write(&self, target: &wgpu::Buffer, bytes: &[u8]) {
        self.write_at(target, 0, bytes);
    }

    pub(crate) fn write_at(&self, target: &wgpu::Buffer, offset: u64, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut state = self.0.lock().unwrap();
        let UploadState { belt, encoder } = &mut *state;
        belt.write_buffer(
            encoder
                .as_mut()
                .expect("staging uploads must be inside a frame"),
            target,
            offset,
            wgpu::BufferSize::new(bytes.len() as u64).unwrap(),
        )
        .copy_from_slice(bytes);
    }

    pub(crate) fn finish(&self) -> wgpu::CommandBuffer {
        let mut state = self.0.lock().unwrap();
        let encoder = state.encoder.take().expect("staging frame must be started");
        state.belt.finish_and_recall_on_submit(&encoder);
        encoder.finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires a GL adapter; run explicitly with --ignored"]
    fn staged_writes_reach_multiple_buffers_and_preserve_offsets_across_frames() {
        pollster::block_on(async {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
                backends: wgpu::Backends::GL,
                ..wgpu::InstanceDescriptor::new_without_display_handle()
            });
            let adapter = instance.request_adapter(&Default::default()).await.unwrap();
            let (device, queue) = adapter.request_device(&Default::default()).await.unwrap();
            let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
            let uploads = StagedUploads::new(&device);
            let buffer = || {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: None,
                    size: 16,
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
                    mapped_at_creation: false,
                })
            };
            let first = buffer();
            let second = buffer();
            let readback = device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 32,
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });

            uploads.begin(&device);
            uploads.write(&first, bytemuck::cast_slice(&[1u32, 2, 3, 4]));
            uploads.write(&second, bytemuck::cast_slice(&[5u32, 6, 7, 8]));
            queue.submit([uploads.finish()]);
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();

            uploads.begin(&device);
            uploads.write_at(&first, 8, bytemuck::cast_slice(&[9u32, 10]));
            let mut encoder = device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_buffer(&first, 0, &readback, 0, 16);
            encoder.copy_buffer_to_buffer(&second, 0, &readback, 16, 16);
            queue.submit([uploads.finish(), encoder.finish()]);
            let (sender, receiver) = std::sync::mpsc::channel();
            readback
                .slice(..)
                .map_async(wgpu::MapMode::Read, move |result| {
                    sender.send(result).unwrap();
                });
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            receiver.recv().unwrap().unwrap();
            let mapped = readback.slice(..).get_mapped_range().unwrap();
            assert_eq!(
                bytemuck::cast_slice::<u8, u32>(&mapped),
                &[1, 2, 9, 10, 5, 6, 7, 8]
            );
            drop(mapped);
            readback.unmap();
            assert!(validation.pop().await.is_none());
        });
    }
}
