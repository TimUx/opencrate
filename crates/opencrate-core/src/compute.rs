// SPDX-License-Identifier: GPL-3.0-or-later
//! Compute backends for track analysis.
//!
//! Analysis runs on one of two paths:
//! - **GPU** (feature `gpu`): batched STFT / filter banks as wgpu compute shaders on
//!   Vulkan (Linux/Windows), Metal (macOS) or DX12 (Windows). Vendor-neutral, no CUDA needed.
//! - **CPU**: `rustfft` (SIMD: AVX/SSE/NEON) parallelized over tracks with `rayon`.
//!
//! Decoding always happens on the CPU; the GPU path only pays off for the FFT-heavy stages,
//! so the analysis pipeline picks the backend at runtime and falls back to the CPU silently.

use serde::Serialize;

/// Description of an available compute device.
#[derive(Debug, Clone, Serialize)]
pub struct DeviceInfo {
    pub name: String,
    /// `vulkan`, `metal`, `dx12`, `gl` or `cpu`.
    pub backend: String,
    /// `discrete_gpu`, `integrated_gpu`, `virtual_gpu`, `software` or `cpu`.
    pub kind: String,
    pub driver: String,
}

/// Lists all compute devices usable for analysis, best first. The CPU is always the last entry.
pub fn available_devices() -> Vec<DeviceInfo> {
    #[allow(unused_mut)]
    let mut devices = Vec::new();
    #[cfg(feature = "gpu")]
    devices.extend(gpu::adapters());
    devices.push(cpu_device());
    devices
}

fn cpu_device() -> DeviceInfo {
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    DeviceInfo {
        name: format!("CPU ({threads} threads, {})", std::env::consts::ARCH),
        backend: "cpu".into(),
        kind: "cpu".into(),
        driver: String::new(),
    }
}

#[cfg(feature = "gpu")]
pub mod gpu {
    //! wgpu device handling.

    use super::DeviceInfo;

    pub(crate) fn instance() -> wgpu::Instance {
        wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            // No validation layers by default (WGPU_VALIDATION=1 etc. still work via env).
            flags: wgpu::InstanceFlags::empty().with_env(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        })
    }

    /// Submits `encoder` and returns its index. wgpu reports a failed submission as `None`;
    /// that has to become an error, or the readback buffer would be read without a result in it.
    pub(crate) fn submit(
        queue: &wgpu::Queue,
        encoder: wgpu::CommandEncoder,
    ) -> Result<wgpu::SubmissionIndex, String> {
        queue
            .submit([encoder.finish()])
            .ok_or_else(|| "GPU submission failed".to_string())
    }

    /// Waits for a submission. The timeout lets a hung GPU end in an error instead of blocking.
    pub(crate) fn wait(device: &wgpu::Device, index: wgpu::SubmissionIndex) -> Result<(), String> {
        device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(index),
                timeout: Some(std::time::Duration::from_secs(60)),
            })
            .map(|_| ())
            .map_err(|e| format!("GPU poll failed: {e}"))
    }

    fn rank(t: wgpu::DeviceType) -> u8 {
        match t {
            wgpu::DeviceType::DiscreteGpu => 0,
            wgpu::DeviceType::IntegratedGpu => 1,
            wgpu::DeviceType::VirtualGpu => 2,
            wgpu::DeviceType::Other => 3,
            wgpu::DeviceType::Cpu => 4,
        }
    }

    /// Hardware adapters, discrete GPUs first.
    pub fn adapters() -> Vec<DeviceInfo> {
        let adapters = pollster::block_on(instance().enumerate_adapters(wgpu::Backends::PRIMARY));
        let mut infos: Vec<wgpu::AdapterInfo> =
            adapters.into_iter().map(|a| a.get_info()).collect();
        infos.sort_by_key(|i| rank(i.device_type));
        // The same GPU can show up twice when several ICD manifests point at one driver.
        let mut seen = std::collections::HashSet::new();
        infos.retain(|i| seen.insert((i.name.clone(), i.backend, i.device, i.vendor)));
        infos
            .into_iter()
            .map(|i| DeviceInfo {
                name: i.name,
                backend: format!("{:?}", i.backend).to_lowercase(),
                kind: match i.device_type {
                    wgpu::DeviceType::DiscreteGpu => "discrete_gpu",
                    wgpu::DeviceType::IntegratedGpu => "integrated_gpu",
                    wgpu::DeviceType::VirtualGpu => "virtual_gpu",
                    wgpu::DeviceType::Cpu => "software",
                    wgpu::DeviceType::Other => "other",
                }
                .into(),
                driver: format!("{} {}", i.driver, i.driver_info).trim().to_string(),
            })
            .collect()
    }

    /// Runs a tiny compute shader (squares 1024 floats) on the best adapter and checks the result.
    /// Returns the adapter name on success. Used by `opencrate gpu-info` and the CI smoke test.
    pub fn self_test() -> Result<String, String> {
        pollster::block_on(self_test_async())
    }

    async fn self_test_async() -> Result<String, String> {
        use wgpu::util::DeviceExt;

        let adapter = instance()
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: None,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| format!("no GPU adapter: {e}"))?;
        let name = adapter.get_info().name;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|e| format!("request_device failed: {e}"))?;

        let input: Vec<f32> = (0..1024).map(|i| i as f32).collect();
        let input_bytes: Vec<u8> = input.iter().flat_map(|f| f.to_le_bytes()).collect();
        let bytes = input_bytes.len() as u64;
        let storage = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("self-test storage"),
            contents: &input_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("self-test readback"),
            size: bytes,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("self-test shader"),
            source: wgpu::ShaderSource::Wgsl(
                "@group(0) @binding(0) var<storage, read_write> data: array<f32>;
                 @compute @workgroup_size(64)
                 fn main(@builtin(global_invocation_id) id: vec3<u32>) {
                     data[id.x] = data[id.x] * data[id.x];
                 }"
                .into(),
            ),
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("self-test pipeline"),
            layout: None,
            module: &module,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: storage.as_entire_binding(),
            }],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.dispatch_workgroups(1024 / 64, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&storage, 0, &readback, 0, bytes);
        let index = submit(&queue, encoder)?;

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        wait(&device, index)?;
        rx.recv()
            .map_err(|e| e.to_string())?
            .map_err(|e| format!("map failed: {e}"))?;
        let data = slice
            .get_mapped_range()
            .map_err(|e| format!("map failed: {e}"))?;
        let ok = data
            .chunks_exact(4)
            .enumerate()
            .all(|(i, c)| f32::from_le_bytes([c[0], c[1], c[2], c[3]]) == (i * i) as f32);
        if ok {
            Ok(name)
        } else {
            Err(format!("wrong compute result on {name}"))
        }
    }
}
