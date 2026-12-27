//! The ground's pipeline, made for what is on the view.
//!
//! A graphics card passes over the branches a pixel does not take: for one, the
//! ground has ONE shader with everything in it, and nothing is ever made while
//! somebody looks. A renderer in software goes through every branch at every
//! pixel, taken or not, so there what a shader COULD do is what it costs. For
//! that one it is made again without the parts that are off (`common.wgsl`'s
//! switches), the first time each set of them is wanted. The picture is the same
//! to the bit: a part is left out only where its own test would have said no.

use super::{Patch, DEPTH, GROUND_DEPTH};
use std::collections::HashMap;

/// The parts, as `common.wgsl` names them, a bit each.
pub const PARTS: [&str; 7] = ["FINE", "SKIES", "YEARS", "RAINS", "CASTS", "CUTS", "READS"];
pub const ALL: u8 = (1 << PARTS.len()) - 1;

const SOURCE: &str = concat!(include_str!("common.wgsl"), include_str!("light.wgsl"), include_str!("clouds.wgsl"), include_str!("source.wgsl"), include_str!("past.wgsl"), include_str!("fabric.wgsl"), include_str!("roads.wgsl"), include_str!("terrain.wgsl"));

pub struct Ground {
    layout: wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    made: HashMap<u8, wgpu::RenderPipeline>,
}

impl Ground {
    pub fn new(layout: wgpu::PipelineLayout, format: wgpu::TextureFormat) -> Ground {
        Ground { layout, format, made: HashMap::new() }
    }

    /// Have the pipeline with these parts, made now if it is not.
    pub fn ready(&mut self, device: &wgpu::Device, parts: u8) {
        if !self.made.contains_key(&parts) {
            let p = self.make(device, parts);
            self.made.insert(parts, p);
        }
    }

    pub fn with(&self, parts: u8) -> &wgpu::RenderPipeline {
        &self.made[&parts]
    }

    fn make(&self, device: &wgpu::Device, parts: u8) -> wgpu::RenderPipeline {
        let mut source = SOURCE.to_string();
        for (k, name) in PARTS.iter().enumerate().filter(|(k, _)| parts >> k & 1 == 0) {
            debug_assert!(source.contains(&format!("const {name}: bool = true;")), "{k}");
            source = source.replace(&format!("const {name}: bool = true;"), &format!("const {name}: bool = false;"));
        }
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some("terrain"), source: wgpu::ShaderSource::Wgsl(source.into()) });
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("terrain"),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout { array_stride: 12, step_mode: wgpu::VertexStepMode::Vertex, attributes: &wgpu::vertex_attr_array![0 => Float32x3] }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<Patch>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![1 => Float32x2, 2 => Uint32x4],
                    }),
                ],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual), // reverse-Z
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[
                    Some(wgpu::ColorTargetState { format: self.format, blend: None, write_mask: wgpu::ColorWrites::ALL }),
                    Some(wgpu::ColorTargetState { format: GROUND_DEPTH, blend: None, write_mask: wgpu::ColorWrites::ALL }),
                ],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}
