// SPDX-License-Identifier: GPL-3.0-or-later
//! GPU spectrum backend: batched radix-2 FFT as wgpu compute shaders (Vulkan / Metal / DX12).
//!
//! Per batch of frames: one `load` pass (window + bit-reversed copy), `log2(N)` butterfly
//! passes (global synchronisation between stages = one dispatch each) and a `magnitude` pass.
//! Twiddle factors and the window are computed in `f64` on the CPU and uploaded, because GPU
//! `sin`/`cos` are only specified to ~1e-3 accuracy.

use std::f64::consts::PI;
use std::sync::mpsc;

use super::spectrum::{Spectrogram, SpectrumBackend};
use crate::compute::gpu::{submit, wait};
use crate::{Error, Result};

const SHADER: &str = r#"
struct Params {
    n: u32,
    log2n: u32,
    hop: u32,
    frames: u32,
    half: u32,
    signal_len: u32,
    bins: u32,
    pad: u32,
};

@group(0) @binding(0) var<uniform> p: Params;
@group(0) @binding(1) var<storage, read> signal: array<f32>;
@group(0) @binding(2) var<storage, read_write> data: array<vec2<f32>>;
@group(0) @binding(3) var<storage, read_write> mags: array<f32>;
@group(0) @binding(4) var<storage, read> twiddle: array<vec2<f32>>;
@group(0) @binding(5) var<storage, read> window: array<f32>;

fn index(gid: vec3<u32>, nwg: vec3<u32>) -> u32 {
    return gid.x + gid.y * nwg.x * 256u;
}

@compute @workgroup_size(256)
fn load(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nwg: vec3<u32>) {
    let idx = index(gid, nwg);
    if (idx >= p.frames * p.n) { return; }
    let f = idx / p.n;
    let i = idx % p.n;
    let s = f * p.hop + i;
    var v = 0.0;
    if (s < p.signal_len) { v = signal[s]; }
    let r = reverseBits(i) >> (32u - p.log2n);
    data[f * p.n + r] = vec2<f32>(v * window[i], 0.0);
}

@compute @workgroup_size(256)
fn butterfly(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nwg: vec3<u32>) {
    let idx = index(gid, nwg);
    let halfn = p.n / 2u;
    if (idx >= p.frames * halfn) { return; }
    let f = idx / halfn;
    let j = idx % halfn;
    let k = j % p.half;
    let i0 = f * p.n + (j / p.half) * 2u * p.half + k;
    let i1 = i0 + p.half;
    let w = twiddle[k * (halfn / p.half)];
    let a = data[i0];
    let b = data[i1];
    let t = vec2<f32>(w.x * b.x - w.y * b.y, w.x * b.y + w.y * b.x);
    data[i0] = a + t;
    data[i1] = a - t;
}

@compute @workgroup_size(256)
fn magnitude(@builtin(global_invocation_id) gid: vec3<u32>, @builtin(num_workgroups) nwg: vec3<u32>) {
    let idx = index(gid, nwg);
    if (idx >= p.frames * p.bins) { return; }
    let f = idx / p.bins;
    let k = idx % p.bins;
    mags[idx] = length(data[f * p.n + k]);
}
"#;

/// Uniform buffer stride (wgpu's minimum dynamic offset alignment is at most 256).
const PARAM_STRIDE: u64 = 256;
const WORKGROUP: u32 = 256;
/// Upper bound for the complex work buffer of one batch.
const MAX_BATCH_BYTES: u64 = 64 << 20;

pub struct GpuBackend {
    device: wgpu::Device,
    queue: wgpu::Queue,
    layout: wgpu::BindGroupLayout,
    load: wgpu::ComputePipeline,
    butterfly: wgpu::ComputePipeline,
    magnitude: wgpu::ComputePipeline,
    name: String,
    max_buffer: u64,
}

fn bytes_f32(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

impl GpuBackend {
    pub fn new() -> Result<Self> {
        pollster::block_on(Self::new_async())
    }

    async fn new_async() -> Result<Self> {
        let adapter = crate::compute::gpu::instance()
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter: false,
                compatible_surface: None,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| Error::Invalid(format!("no GPU adapter: {e}")))?;
        let info = adapter.get_info();
        if info.device_type == wgpu::DeviceType::Cpu {
            return Err(Error::Invalid(format!(
                "only a software adapter is available ({})",
                info.name
            )));
        }
        let limits = adapter.limits();
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("opencrate analysis"),
                required_limits: wgpu::Limits {
                    max_storage_buffer_binding_size: limits.max_storage_buffer_binding_size,
                    max_buffer_size: limits.max_buffer_size,
                    ..wgpu::Limits::default()
                },
                ..Default::default()
            })
            .await
            .map_err(|e| Error::Invalid(format!("GPU request_device failed: {e}")))?;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("stft"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let storage = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stft"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: true,
                        min_binding_size: wgpu::BufferSize::new(32),
                    },
                    count: None,
                },
                storage(1, true),
                storage(2, false),
                storage(3, false),
                storage(4, true),
                storage(5, true),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stft"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |entry: &str| {
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(entry),
                layout: Some(&pipeline_layout),
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
        };
        let (load, butterfly, magnitude) = (
            pipeline("load"),
            pipeline("butterfly"),
            pipeline("magnitude"),
        );
        let max_buffer = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size)
            .min(MAX_BATCH_BYTES);
        Ok(Self {
            device,
            queue,
            layout,
            load,
            butterfly,
            magnitude,
            name: format!("GPU ({}, {:?})", info.name, info.backend),
            max_buffer,
        })
    }

    fn buffer(&self, label: &str, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: size.max(16),
            usage,
            mapped_at_creation: false,
        })
    }
}

/// Splits `count` work items into a 2-D dispatch of 256-thread workgroups.
fn dispatch(pass: &mut wgpu::ComputePass<'_>, count: u32) {
    let groups = count.div_ceil(WORKGROUP);
    let x = groups.min(65_535);
    let y = groups.div_ceil(x);
    pass.dispatch_workgroups(x, y, 1);
}

impl SpectrumBackend for GpuBackend {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn magnitudes(&self, signal: &[f32], frame: usize, hop: usize) -> Result<Spectrogram> {
        assert!(frame.is_power_of_two() && frame >= 2 && hop > 0);
        let frames = Spectrogram::frame_count(signal.len(), frame, hop);
        let bins = frame / 2 + 1;
        let log2n = frame.trailing_zeros();
        let n = frame as u64;
        let batch = ((self.max_buffer / (n * 8)) as usize).clamp(1, frames);

        // Constant tables.
        let twiddle: Vec<f32> = (0..frame / 2)
            .flat_map(|k| {
                let a = -2.0 * PI * k as f64 / frame as f64;
                [a.cos() as f32, a.sin() as f32]
            })
            .collect();
        let window: Vec<f32> = (0..frame)
            .map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / frame as f64).cos()) as f32)
            .collect();
        use wgpu::BufferUsages as U;
        let twiddle_buf = self.buffer(
            "twiddle",
            (twiddle.len() * 4) as u64,
            U::STORAGE | U::COPY_DST,
        );
        self.queue
            .write_buffer(&twiddle_buf, 0, &bytes_f32(&twiddle));
        let window_buf = self.buffer(
            "window",
            (window.len() * 4) as u64,
            U::STORAGE | U::COPY_DST,
        );
        self.queue.write_buffer(&window_buf, 0, &bytes_f32(&window));

        let max_signal = (batch - 1) * hop + frame;
        let signal_buf = self.buffer("signal", (max_signal * 4) as u64, U::STORAGE | U::COPY_DST);
        let data_buf = self.buffer("data", batch as u64 * n * 8, U::STORAGE);
        let mag_bytes = (batch * bins * 4) as u64;
        let mag_buf = self.buffer("mags", mag_bytes, U::STORAGE | U::COPY_SRC);
        let readback = self.buffer("readback", mag_bytes, U::MAP_READ | U::COPY_DST);
        let stages = log2n as u64 + 1; // load/magnitude + one per butterfly stage
        let param_buf = self.buffer("params", stages * PARAM_STRIDE, U::UNIFORM | U::COPY_DST);
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stft"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &param_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(32),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: signal_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: data_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: mag_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: twiddle_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: window_buf.as_entire_binding(),
                },
            ],
        });

        let mut data = vec![0f32; frames * bins];
        let mut f0 = 0;
        while f0 < frames {
            let count = batch.min(frames - f0);
            let start = f0 * hop;
            let end = (start + (count - 1) * hop + frame).min(signal.len());
            let slice = if start < signal.len() {
                &signal[start..end]
            } else {
                &[][..]
            };
            if !slice.is_empty() {
                self.queue.write_buffer(&signal_buf, 0, &bytes_f32(slice));
            }
            // Params: index 0 for load/magnitude, index s for butterfly stage s (half = 2^(s-1)).
            let mut params = vec![0u8; (stages * PARAM_STRIDE) as usize];
            for s in 0..stages {
                let half = if s == 0 { 1 } else { 1u32 << (s - 1) };
                let vals = [
                    frame as u32,
                    log2n,
                    hop as u32,
                    count as u32,
                    half,
                    slice.len() as u32,
                    bins as u32,
                    0,
                ];
                let off = (s * PARAM_STRIDE) as usize;
                for (i, v) in vals.iter().enumerate() {
                    params[off + i * 4..off + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
            self.queue.write_buffer(&param_buf, 0, &params);

            let mut encoder = self.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                pass.set_pipeline(&self.load);
                pass.set_bind_group(0, &bind_group, &[0]);
                dispatch(&mut pass, (count * frame) as u32);
                pass.set_pipeline(&self.butterfly);
                for s in 1..stages {
                    pass.set_bind_group(0, &bind_group, &[(s * PARAM_STRIDE) as u32]);
                    dispatch(&mut pass, (count * frame / 2) as u32);
                }
                pass.set_pipeline(&self.magnitude);
                pass.set_bind_group(0, &bind_group, &[0]);
                dispatch(&mut pass, (count * bins) as u32);
            }
            let bytes = (count * bins * 4) as u64;
            encoder.copy_buffer_to_buffer(&mag_buf, 0, &readback, 0, bytes);
            let index = submit(&self.queue, encoder).map_err(Error::Invalid)?;

            let slice = readback.slice(..bytes);
            let (tx, rx) = mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            wait(&self.device, index).map_err(Error::Invalid)?;
            rx.recv()
                .map_err(|e| Error::Invalid(e.to_string()))?
                .map_err(|e| Error::Invalid(format!("GPU map failed: {e}")))?;
            {
                let mapped = slice
                    .get_mapped_range()
                    .map_err(|e| Error::Invalid(format!("GPU map failed: {e}")))?;
                let out = &mut data[f0 * bins..(f0 + count) * bins];
                for (o, c) in out.iter_mut().zip(mapped.chunks_exact(4)) {
                    *o = f32::from_le_bytes([c[0], c[1], c[2], c[3]]);
                }
            }
            readback.unmap();
            f0 += count;
        }
        Ok(Spectrogram {
            frames,
            bins,
            frame_size: frame,
            hop,
            data,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::spectrum::CpuBackend;
    use crate::analysis::synth;

    #[test]
    fn matches_the_cpu_backend() {
        let gpu = match GpuBackend::new() {
            Ok(g) => g,
            Err(e) => {
                eprintln!("skipped: {e}");
                return;
            }
        };
        let x = synth::drum_loop(128.0, 0.1, 30.0, 22_050, 5);
        for (frame, hop) in [(1024, 128), (8192, 4096), (64, 64)] {
            let c = CpuBackend.magnitudes(&x, frame, hop).unwrap();
            let g = gpu.magnitudes(&x, frame, hop).unwrap();
            assert_eq!((g.frames, g.bins), (c.frames, c.bins));
            let max = c.data.iter().cloned().fold(0f32, f32::max);
            let err = c
                .data
                .iter()
                .zip(&g.data)
                .map(|(a, b)| (a - b).abs())
                .fold(0f32, f32::max);
            assert!(err / max < 1e-4, "{frame}/{hop}: rel. error {}", err / max);
        }
    }
}
