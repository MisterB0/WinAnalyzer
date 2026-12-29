//! Draws an [`Animation`] with the graphics card.

use std::num::NonZeroU64;
use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use eframe::egui_wgpu::wgpu::{self, util::DeviceExt as _};
use eframe::egui_wgpu::{CallbackResources, CallbackTrait, RenderState, ScreenDescriptor};
use winanalyzer_core::FileType;

use crate::anim::{Animation, BoxInstance, PointInstance};

pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
pub const SAMPLES: u32 = 4;

const POINT_ATTRIBUTES: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32, 2 => Float32x3, 3 => Float32,
    4 => Float32, 5 => Float32, 6 => Uint32, 7 => Uint32
];
const BOX_ATTRIBUTES: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32, 2 => Float32x3, 3 => Float32,
    4 => Float32x3, 5 => Float32x3
];

/// Color of a file type, the same in the scene and in the side panel.
pub fn color(file_type: FileType) -> [u8; 3] {
    match file_type {
        FileType::Video => [0xf0, 0x44, 0x7a],
        FileType::Image => [0xff, 0xb3, 0x1a],
        FileType::Game => [0x4f, 0x7d, 0xff],
        FileType::Code => [0x1f, 0xc7, 0xa4],
        FileType::Document => [0xb5, 0x6c, 0xf0],
        FileType::Audio => [0xff, 0x7a, 0x3d],
        FileType::Archive => [0xc9, 0xe0, 0x4a],
        FileType::Other => [0xa3, 0xb1, 0xbb],
    }
}

/// Matches `Frame` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct Frame {
    pub matrix: [[f32; 4]; 4],
    pub colors: [[f32; 4]; FileType::COUNT],
    pub canvas: [f32; 2],
    pub point_scale: f32,
    pub time: f32,
    pub duration: f32,
    pub pixel: f32,
    pub highlight: u32,
    pub padding: u32,
}

/// Instances of one scene. Uploaded once, then only the [`Frame`] changes.
pub struct Geometry {
    version: u64,
    points: Vec<PointInstance>,
    boxes: Vec<BoxInstance>,
}

impl Geometry {
    #[cfg(test)]
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn new(animation: &Animation) -> Arc<Geometry> {
        Arc::new(Geometry {
            version: animation.version,
            points: animation.instances().to_vec(),
            boxes: animation.boxes().to_vec(),
        })
    }
}

struct Buffers {
    version: u64,
    points: wgpu::Buffer,
    point_count: u32,
    boxes: wgpu::Buffer,
    box_count: u32,
}

pub struct SceneRenderer {
    points: wgpu::RenderPipeline,
    boxes: wgpu::RenderPipeline,
    frame: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    buffers: Option<Buffers>,
    /// Whether the target converts linear to sRGB on its own.
    linear: bool,
}

impl SceneRenderer {
    /// Makes the renderer available to [`ScenePaint`].
    pub fn install(state: &RenderState) {
        let renderer = SceneRenderer::new(&state.device, state.target_format);
        state.renderer.write().callback_resources.insert(renderer);
    }

    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> SceneRenderer {
        let shader = device.create_shader_module(wgpu::include_wgsl!("scene.wgsl"));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("scene"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(size_of::<Frame>() as u64),
                },
                count: None,
            }],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("scene"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |name, stages: [&str; 2], topology, instance, blend, depth_write| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(stages[0]),
                    compilation_options: Default::default(),
                    buffers: &[Some(instance)],
                },
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::LessEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(stages[1]),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let points = pipeline(
            "points",
            ["point_vertex", "point_fragment"],
            wgpu::PrimitiveTopology::TriangleStrip,
            wgpu::VertexBufferLayout {
                array_stride: size_of::<PointInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &POINT_ATTRIBUTES,
            },
            None,
            true,
        );
        let boxes = pipeline(
            "boxes",
            ["box_vertex", "box_fragment"],
            wgpu::PrimitiveTopology::LineList,
            wgpu::VertexBufferLayout {
                array_stride: size_of::<BoxInstance>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &BOX_ATTRIBUTES,
            },
            Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
            false,
        );
        let frame = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene frame"),
            size: size_of::<Frame>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: frame.as_entire_binding(),
            }],
        });
        SceneRenderer {
            points,
            boxes,
            frame,
            bind_group,
            buffers: None,
            linear: format.is_srgb(),
        }
    }

    fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        geometry: &Geometry,
        mut frame: Frame,
    ) {
        frame.colors = FileType::ALL.map(|t| {
            let [r, g, b] = color(t).map(|c| {
                let c = f32::from(c) / 255.0;
                if self.linear { c.powf(2.2) } else { c }
            });
            [r, g, b, 1.0]
        });
        queue.write_buffer(&self.frame, 0, bytemuck::bytes_of(&frame));
        if self.buffers.as_ref().map(|b| b.version) != Some(geometry.version) {
            let buffer = |label, contents| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents,
                    usage: wgpu::BufferUsages::VERTEX,
                })
            };
            self.buffers = Some(Buffers {
                version: geometry.version,
                points: buffer("points", bytemuck::cast_slice(&geometry.points)),
                point_count: geometry.points.len() as u32,
                boxes: buffer("boxes", bytemuck::cast_slice(&geometry.boxes)),
                box_count: geometry.boxes.len() as u32,
            });
        }
    }

    fn draw(&self, pass: &mut wgpu::RenderPass<'_>) {
        let Some(buffers) = &self.buffers else { return };
        pass.set_bind_group(0, &self.bind_group, &[]);
        if buffers.point_count > 0 {
            pass.set_pipeline(&self.points);
            pass.set_vertex_buffer(0, buffers.points.slice(..));
            pass.draw(0..4, 0..buffers.point_count);
        }
        if buffers.box_count > 0 {
            pass.set_pipeline(&self.boxes);
            pass.set_vertex_buffer(0, buffers.boxes.slice(..));
            pass.draw(0..24, 0..buffers.box_count);
        }
    }
}

/// Hands one frame to egui.
pub struct ScenePaint {
    pub geometry: Arc<Geometry>,
    pub frame: Frame,
}

impl CallbackTrait for ScenePaint {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(renderer) = resources.get_mut::<SceneRenderer>() {
            renderer.prepare(device, queue, &self.geometry, self.frame);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: eframe::egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        if let Some(renderer) = resources.get::<SceneRenderer>() {
            renderer.draw(pass);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anim::Motion;
    use crate::camera::{Camera, Pose};
    use winanalyzer_core::{DirBatch, EntryKind, Tree, ViewOptions, layout_boxes};

    const SIZE: u32 = 256;

    /// Renders one file inside the root box and returns the pixels, or `None` without a GPU.
    fn draw(highlight: u32) -> Option<Vec<[u8; 4]>> {
        let mut tree = Tree::new(std::path::Path::new("root"));
        let mut batch = DirBatch::new();
        let name: Vec<u16> = "film.mp4".encode_utf16().collect();
        batch.push(&name, EntryKind::File, 5000, 5000, 0);
        tree.insert(Tree::ROOT, &batch);
        let options = ViewOptions {
            budget: 10,
            unread: 0,
            finished: true,
            flat: false,
            now: 0,
        };
        let scene = Arc::new(layout_boxes(&tree, Tree::ROOT, &options));
        let mut animation = Animation::new();
        let still = Motion {
            duration: 0.0,
            spread: 0.0,
            rising: false,
            source: None,
        };
        animation.retarget(Arc::clone(&scene), 0.0, &still);
        let mut camera = Camera::new(Pose::SOLID);
        camera.size = [f64::from(SIZE); 2];
        camera.frame(scene.boxes[0].center, scene.boxes[0].half, 0.0, 0.0);
        camera.pose = camera.goal;

        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).ok()?;
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).ok()?;
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let mut renderer = SceneRenderer::new(&device, format);
        let frame = Frame {
            matrix: camera.matrix(animation.origin, animation.scale),
            canvas: [SIZE as f32; 2],
            point_scale: SIZE as f32 / 2.0 / (camera.pose.fov as f32 / 2.0).tan(),
            time: 1.0,
            duration: animation.duration,
            pixel: 1.0,
            highlight,
            ..Frame::zeroed()
        };
        renderer.prepare(&device, &queue, &Geometry::new(&animation), frame);

        let texture = |format, samples, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: SIZE,
                    height: SIZE,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
        };
        let attachment = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let smooth = texture(format, SAMPLES, attachment).create_view(&Default::default());
        let depth = texture(DEPTH_FORMAT, SAMPLES, attachment).create_view(&Default::default());
        let target = texture(format, 1, attachment | wgpu::TextureUsages::COPY_SRC);
        let target_view = target.create_view(&Default::default());
        let output = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: u64::from(SIZE * SIZE * 4),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &smooth,
                    depth_slice: None,
                    resolve_target: Some(&target_view),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            renderer.draw(&mut pass);
        }
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &output,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(SIZE * 4),
                    rows_per_image: None,
                },
            },
            target.size(),
        );
        queue.submit([encoder.finish()]);
        output
            .slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = output.slice(..).get_mapped_range().unwrap().to_vec();
        Some(bytemuck::cast_slice(&bytes).to_vec())
    }

    #[test]
    fn points_and_boxes_are_drawn() {
        let Some(pixels) = draw(FileType::COUNT as u32) else {
            eprintln!("skipped: no graphics adapter");
            return;
        };
        // A radius of 4.2 pixels covers 55 of them.
        let pink = |p: &&[u8; 4]| p[0] > 180 && p[1] < 100 && p[2] > 80;
        let gray = |p: &&[u8; 4]| p[0] > 40 && p[0] == p[1] && p[1] == p[2];
        let found = pixels.iter().filter(pink).count();
        assert!((30..90).contains(&found), "{found} pink pixels");
        let found = pixels.iter().filter(gray).count();
        assert!((300..6000).contains(&found), "{found} gray pixels");
        assert_eq!(pixels[0][..3], [0, 0, 0]);
    }

    #[test]
    fn other_types_fade_when_one_is_highlighted() {
        let Some(pixels) = draw(FileType::Audio as u32) else {
            eprintln!("skipped: no graphics adapter");
            return;
        };
        assert!(!pixels.iter().any(|p| p[0] > 180 && p[1] < 100));
        assert!(pixels.iter().any(|p| p[0] > 35 && p[1] < 25 && p[2] > 15));
    }
}
