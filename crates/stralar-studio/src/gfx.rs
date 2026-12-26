//! Zeichnet Druckplatte, Teile, Bahnen und Oberfläche mit der Grafikkarte.

use crate::font::ATLAS;
use crate::theme::Theme;
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Vertex {
    pub at: [f32; 3],
    pub normal: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Bead {
    pub a: [f32; 3],
    pub b: [f32; 3],
    /// Breite und Höhe.
    pub size: [f32; 2],
    pub color: [u8; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct Quad {
    pub rect: [f32; 4],
    pub clip: [f32; 4],
    pub color: [f32; 4],
    pub extra: [f32; 4],
    /// Art, Radius, Randbreite.
    pub params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view: [[f32; 4]; 4],
    eye: [f32; 4],
    screen: [f32; 4],
    bed: [f32; 4],
    bed_line: [f32; 4],
    bed_size: [f32; 4],
}

/// Ein Körper auf der Grafikkarte.
pub struct Mesh {
    buffer: wgpu::Buffer,
    count: u32,
}

/// Bahnen auf der Grafikkarte, nach Schichten geordnet.
pub struct Beads {
    buffer: wgpu::Buffer,
    pub count: u32,
}

/// Der räumliche Teil eines Bildes.
pub struct Scene<'a> {
    pub view: [[f32; 4]; 4],
    pub eye: [f32; 3],
    /// Ausschnitt in echten Bildpunkten.
    pub area: [f32; 4],
    pub bed: [f32; 2],
    pub parts: Vec<(&'a Mesh, [f32; 3], [f32; 4])>,
    pub beads: Option<(&'a Beads, std::ops::Range<u32>)>,
}

pub struct Gfx {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    globals: wgpu::Buffer,
    atlas: wgpu::Texture,
    group: wgpu::BindGroup,
    mesh: wgpu::RenderPipeline,
    bead: wgpu::RenderPipeline,
    bed: wgpu::RenderPipeline,
    ui: wgpu::RenderPipeline,
    targets: Option<(u32, u32, wgpu::TextureView, wgpu::TextureView)>,
    quads: Option<wgpu::Buffer>,
}

const SAMPLES: u32 = 4;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

impl Gfx {
    pub fn new(adapter: &wgpu::Adapter, format: wgpu::TextureFormat) -> Result<Self, String> {
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: None,
            required_features: wgpu::Features::empty(),
            required_limits: adapter.limits(),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }))
        .map_err(|e| e.to_string())?;
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let atlas = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: ATLAS,
                height: ATLAS,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                entry(
                    0,
                    both,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(
                    1,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
                entry(
                    2,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                ),
            ],
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: globals.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(
                        &atlas.create_view(&Default::default()),
                    ),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        use wgpu::VertexStepMode::{Instance, Vertex as PerVertex};
        let of_vertex = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3];
        let of_part = wgpu::vertex_attr_array![2 => Float32x3, 3 => Float32x4];
        let of_bead =
            wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Unorm8x4];
        let of_quad = wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4];
        let buffer = |size: usize, step_mode, attributes| {
            Some(wgpu::VertexBufferLayout {
                array_stride: size as u64,
                step_mode,
                attributes,
            })
        };
        let make = |vs, fs, buffers: &[Option<wgpu::VertexBufferLayout<'_>>], solid: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: solid.then(|| wgpu::DepthStencilState {
                    format: DEPTH,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Less),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: wgpu::MultisampleState {
                    count: if solid { SAMPLES } else { 1 },
                    ..Default::default()
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: (!solid).then_some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let mesh = make(
            "vs_mesh",
            "fs_lit",
            &[
                buffer(size_of::<Vertex>(), PerVertex, &of_vertex),
                buffer(28, Instance, &of_part),
            ],
            true,
        );
        let bead = make(
            "vs_bead",
            "fs_lit",
            &[buffer(size_of::<Bead>(), Instance, &of_bead)],
            true,
        );
        let bed = make("vs_bed", "fs_bed", &[], true);
        let ui = make(
            "vs_ui",
            "fs_ui",
            &[buffer(size_of::<Quad>(), Instance, &of_quad)],
            false,
        );
        Ok(Self {
            device,
            queue,
            format,
            globals,
            atlas,
            group,
            mesh,
            bead,
            bed,
            ui,
            targets: None,
            quads: None,
        })
    }

    fn vertex_buffer<T: Pod>(&self, data: &[T]) -> wgpu::Buffer {
        self.device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: None,
                contents: bytemuck::cast_slice(data),
                usage: wgpu::BufferUsages::VERTEX,
            })
    }

    pub fn load_mesh(&self, vertices: &[Vertex]) -> Mesh {
        Mesh {
            buffer: self.vertex_buffer(vertices),
            count: vertices.len() as u32,
        }
    }

    /// Bahnen laden. Was über die Grenze der Grafikkarte geht, fällt weg.
    pub fn load_beads(&self, beads: &[Bead]) -> Option<Beads> {
        let most = self.device.limits().max_buffer_size as usize / size_of::<Bead>();
        let beads = &beads[..beads.len().min(most)];
        (!beads.is_empty()).then(|| Beads {
            buffer: self.vertex_buffer(beads),
            count: beads.len() as u32,
        })
    }

    pub fn set_atlas(&self, pixels: &[u8]) {
        self.queue.write_texture(
            self.atlas.as_image_copy(),
            pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(ATLAS),
                rows_per_image: None,
            },
            self.atlas.size(),
        );
    }

    fn target(&self, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::TextureView {
        self.device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: w,
                    height: h,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: SAMPLES,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default())
    }

    pub fn draw(
        &mut self,
        to: &wgpu::TextureView,
        size: [u32; 2],
        theme: &Theme,
        scene: Option<&Scene<'_>>,
        quads: &[Quad],
    ) {
        let [w, h] = size;
        if self.targets.as_ref().is_none_or(|t| (t.0, t.1) != (w, h)) {
            self.targets = Some((
                w,
                h,
                self.target(w, h, self.format),
                self.target(w, h, DEPTH),
            ));
        }
        let bytes: &[u8] = bytemuck::cast_slice(quads);
        if self
            .quads
            .as_ref()
            .is_none_or(|b| b.size() < bytes.len() as u64)
        {
            self.quads = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (bytes.len() as u64 * 2).max(64 * 1024),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let (Some((_, _, color, depth)), Some(quad_buffer)) = (&self.targets, &self.quads) else {
            return;
        };
        self.queue.write_buffer(quad_buffer, 0, bytes);
        let bed = scene.map_or([1.0; 2], |s| s.bed);
        let eye = scene.map_or([0.0; 3], |s| s.eye);
        self.queue.write_buffer(
            &self.globals,
            0,
            bytemuck::bytes_of(&Globals {
                view: scene.map_or([[0.0; 4]; 4], |s| s.view),
                eye: [eye[0], eye[1], eye[2], 0.0],
                screen: [w as f32, h as f32, 0.0, 0.0],
                bed: theme.bed,
                bed_line: theme.bed_line,
                bed_size: [bed[0], bed[1], 0.0, 0.0],
            }),
        );
        let [r, g, b, _] = theme.background.map(f64::from);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: color,
                    depth_slice: None,
                    resolve_target: Some(to),
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a: 1.0 }),
                        store: wgpu::StoreOp::Discard,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Discard,
                    }),
                    stencil_ops: None,
                }),
                ..Default::default()
            });
            if let Some(s) = scene {
                let [x, y, sw, sh] = s.area;
                let (x, y) = (x.clamp(0.0, w as f32 - 1.0), y.clamp(0.0, h as f32 - 1.0));
                let (sw, sh) = (sw.clamp(1.0, w as f32 - x), sh.clamp(1.0, h as f32 - y));
                pass.set_viewport(x, y, sw, sh, 0.0, 1.0);
                pass.set_bind_group(0, &self.group, &[]);
                if s.eye[2] > 0.0 {
                    pass.set_pipeline(&self.bed);
                    pass.draw(0..6, 0..1);
                }
                let list: Vec<[f32; 7]> = s
                    .parts
                    .iter()
                    .map(|(_, o, c)| [o[0], o[1], o[2], c[0], c[1], c[2], c[3]])
                    .collect();
                if !list.is_empty() {
                    let instances = self.vertex_buffer(&list);
                    pass.set_pipeline(&self.mesh);
                    for (i, (mesh, _, _)) in s.parts.iter().enumerate() {
                        pass.set_vertex_buffer(0, mesh.buffer.slice(..));
                        // Versatz statt Startnummer: Die kennt altes OpenGL nicht
                        pass.set_vertex_buffer(1, instances.slice(i as u64 * 28..));
                        pass.draw(0..mesh.count, 0..1);
                    }
                }
                if let Some((beads, range)) = &s.beads {
                    pass.set_pipeline(&self.bead);
                    pass.set_vertex_buffer(0, beads.buffer.slice(..));
                    pass.draw(
                        0..36,
                        range.start.min(beads.count)..range.end.min(beads.count),
                    );
                }
            }
        }
        if !quads.is_empty() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: to,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.ui);
            pass.set_bind_group(0, &self.group, &[]);
            pass.set_vertex_buffer(0, quad_buffer.slice(..));
            pass.draw(0..6, 0..quads.len() as u32);
        }
        self.queue.submit([encoder.finish()]);
    }
}
