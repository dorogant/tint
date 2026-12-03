//! What Beams, Rain and Highway hold on the GPU: the counterpart of their
//! pipelines and of `Targets` in Sources/Floe/Views/ReactiveBackground.swift.
//!
//! A kind's pipelines are compiled when it is first chosen and stay for good,
//! as the Mac's do. The pictures it draws into on the way to the window
//! (Beams' smoke, Highway's street three times over) are made when it is first
//! drawn at a size and given back when another kind is drawn: at 1539x975 that
//! is 8.6 MB of street nobody is looking at under Fluid.

use std::mem::size_of;

use crate::animator::{BeamUniforms, DefocusUniforms, HighwayScene, HighwayUniforms, RainPaneUniforms, RainUniforms};
use crate::shader;

/// Beams' smoke: how thick the fog is, and how it billows. Two numbers a pixel.
const HAZE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
/// Highway's pictures hold light far above white (a head lamp is 22 where a wall is 0.01).
const LIGHT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The street sharp and out of focus are each kept at three sizes, as on the Mac.
const STREET_SIZES: u32 = 3;

fn module(device: &wgpu::Device, label: &str, source: String) -> wgpu::ShaderModule {
    device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Wgsl(source.into()) })
}

/// A triangle over the whole target that overwrites every pixel. The layout is
/// the one the entry point implies: only the bindings it reads.
fn pipeline(device: &wgpu::Device, module: &wgpu::ShaderModule, label: &str, fragment: &str, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(label),
        layout: None,
        vertex: wgpu::VertexState { module, entry_point: Some(shader::VERTEX), compilation_options: Default::default(), buffers: &[] },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module,
            entry_point: Some(fragment),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::ALL })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

fn uniform_buffer(device: &wgpu::Device, label: &str, size: usize) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: size as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn texture(device: &wgpu::Device, label: &str, format: wgpu::TextureFormat, size: (u32, u32), sizes: u32) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
        mip_level_count: sizes,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}

/// One size of a picture, to draw into or to halve.
fn level(texture: &wgpu::Texture, level: u32) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor { base_mip_level: level, mip_level_count: Some(1), ..Default::default() })
}

/// How many sizes a picture this large has, up to `most`: each half the one before, down to one pixel.
fn sizes(size: (u32, u32), most: u32) -> u32 {
    (u32::BITS - size.0.max(size.1).leading_zeros()).clamp(1, most)
}

fn bytes(format: wgpu::TextureFormat, size: (u32, u32), sizes: u32) -> u64 {
    let pixel = u64::from(format.block_copy_size(None).unwrap_or(4));
    (0..sizes).map(|level| u64::from((size.0 >> level).max(1)) * u64::from((size.1 >> level).max(1)) * pixel).sum()
}

fn fill(encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, pipeline: &wgpu::RenderPipeline, group: &wgpu::BindGroup, label: &str) {
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: target,
            depth_slice: None,
            resolve_target: None,
            // The triangle covers every pixel; clearing first costs nothing
            // and leaves no stale frame behind if a driver disagrees.
            ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[]);
    pass.draw(0..3, 0..1);
}

fn pixels(width: f32, height: f32) -> (u32, u32) {
    (width.max(1.0) as u32, height.max(1.0) as u32)
}

/// Beams: the smoke small first, then the light over it (`encodeBeams`).
pub(crate) struct Beams {
    haze: wgpu::RenderPipeline,
    light: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    sampler: wgpu::Sampler,
    /// The smoke pass reads the uniforms and nothing else.
    smoke: wgpu::BindGroup,
    surface: Option<Smoke>,
}

/// The smoke for a drawable of one size, and the light pass's view of it.
struct Smoke {
    drawable: (u32, u32),
    size: (u32, u32),
    haze: wgpu::TextureView,
    light: wgpu::BindGroup,
}

impl Beams {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Beams {
        let module = module(device, "Beams", shader::beams());
        let haze = pipeline(device, &module, "Beams smoke", shader::HAZE_FRAGMENT, HAZE_FORMAT);
        let light = pipeline(device, &module, "Beams light",
            if format.is_srgb() { shader::BEAMS_FRAGMENT_SRGB } else { shader::BEAMS_FRAGMENT }, format);
        let uniforms = uniform_buffer(device, "Beams uniforms", size_of::<BeamUniforms>());
        // `filter::linear, address::clamp_to_edge`, as the Mac's `filtered`.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Beams smoke"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let smoke = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Beams smoke"),
            layout: &haze.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() }],
        });
        Beams { haze, light, uniforms, sampler, smoke, surface: None }
    }

    pub(crate) fn release(&mut self) {
        self.surface = None;
    }

    pub(crate) fn texture_bytes(&self) -> u64 {
        self.surface.as_ref().map_or(0, |surface| bytes(HAZE_FORMAT, surface.size, 1))
    }

    /// A quarter of the drawable each way (`Targets.haze`): the smoke has no
    /// detail finer than that, and the light pass reads it through a smooth filter.
    pub(crate) fn haze_size(drawable: (u32, u32)) -> (u32, u32) {
        (drawable.0.div_ceil(4).max(1), drawable.1.div_ceil(4).max(1))
    }

    fn fit(&mut self, device: &wgpu::Device, drawable: (u32, u32)) -> &Smoke {
        if self.surface.as_ref().is_none_or(|surface| surface.drawable != drawable) {
            let size = Self::haze_size(drawable);
            let haze = level(&texture(device, "Beams smoke", HAZE_FORMAT, size, 1), 0);
            let light = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Beams light"),
                layout: &self.light.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: self.uniforms.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&haze) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                ],
            });
            self.surface = Some(Smoke { drawable, size, haze, light });
        }
        self.surface.as_ref().unwrap()
    }

    pub(crate) fn encode(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder,
                         target: &wgpu::TextureView, uniforms: &BeamUniforms) {
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(uniforms));
        self.fit(device, pixels(uniforms.size[0], uniforms.size[1]));
        let surface = self.surface.as_ref().unwrap();
        fill(encoder, &surface.haze, &self.haze, &self.smoke, "Beams smoke");
        fill(encoder, target, &self.light, &surface.light, "Beams light");
    }
}

/// Rain: one pass, and nothing kept between frames.
pub(crate) struct Rain {
    pipeline: wgpu::RenderPipeline,
    uniforms: wgpu::Buffer,
    group: wgpu::BindGroup,
}

impl Rain {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Rain {
        let module = module(device, "Rain", shader::rain());
        let pipeline = pipeline(device, &module, "Rain",
            if format.is_srgb() { shader::RAIN_FRAGMENT_SRGB } else { shader::RAIN_FRAGMENT }, format);
        let uniforms = uniform_buffer(device, "Rain uniforms", size_of::<RainUniforms>());
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Rain"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() }],
        });
        Rain { pipeline, uniforms, group }
    }

    pub(crate) fn encode(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, uniforms: &RainUniforms) {
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(uniforms));
        fill(encoder, target, &self.pipeline, &self.group, "Rain");
    }
}

/// Highway: the street sharp, out of focus twice, and Rain's pane over the
/// three (`encodeStreet`, `encodeHighway`).
pub(crate) struct Highway {
    street: wgpu::RenderPipeline,
    defocus: wgpu::RenderPipeline,
    halve: wgpu::RenderPipeline,
    pane: wgpu::RenderPipeline,
    street_uniforms: wgpu::Buffer,
    near_uniforms: wgpu::Buffer,
    far_uniforms: wgpu::Buffer,
    pane_uniforms: wgpu::Buffer,
    sampler: wgpu::Sampler,
    scene: wgpu::BindGroup,
    surface: Option<Street>,
}

/// One step down in size: the smaller picture to draw into, and the larger to read.
struct Halving {
    into: wgpu::TextureView,
    from: wgpu::BindGroup,
}

/// The street's pictures for a drawable of one size.
struct Street {
    drawable: (u32, u32),
    bytes: u64,
    sharp: wgpu::TextureView,
    soft: wgpu::TextureView,
    bloom: wgpu::TextureView,
    sharp_smaller: Vec<Halving>,
    soft_smaller: Vec<Halving>,
    near: wgpu::BindGroup,
    far: wgpu::BindGroup,
    pane: wgpu::BindGroup,
}

impl Highway {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Highway {
        let module = module(device, "Highway", shader::highway());
        let street = pipeline(device, &module, "Highway street", shader::HIGHWAY_FRAGMENT, LIGHT_FORMAT);
        let defocus = pipeline(device, &module, "Highway defocus", shader::DEFOCUS_FRAGMENT, LIGHT_FORMAT);
        let halve = pipeline(device, &module, "Highway halve", shader::HALVE_FRAGMENT, LIGHT_FORMAT);
        let pane = pipeline(device, &module, "Highway pane",
            if format.is_srgb() { shader::HIGHWAY_PANE_FRAGMENT_SRGB } else { shader::HIGHWAY_PANE_FRAGMENT }, format);
        let street_uniforms = uniform_buffer(device, "Highway street", size_of::<HighwayUniforms>());
        let near_uniforms = uniform_buffer(device, "Highway near blur", size_of::<DefocusUniforms>());
        let far_uniforms = uniform_buffer(device, "Highway far blur", size_of::<DefocusUniforms>());
        let pane_uniforms = uniform_buffer(device, "Highway pane", size_of::<RainPaneUniforms>());
        // `filter::linear, mip_filter::linear, address::clamp_to_edge`, as the Mac's `hwSampler`.
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Highway"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let scene = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Highway street"),
            layout: &street.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: street_uniforms.as_entire_binding() }],
        });
        Highway { street, defocus, halve, pane, street_uniforms, near_uniforms, far_uniforms, pane_uniforms, sampler, scene, surface: None }
    }

    pub(crate) fn release(&mut self) {
        self.surface = None;
    }

    pub(crate) fn texture_bytes(&self) -> u64 {
        self.surface.as_ref().map_or(0, |surface| surface.bytes)
    }

    /// Makes the street's pictures for a drawable of this size if they aren't
    /// there; true when it did, and whatever was drawn before is gone.
    pub(crate) fn fit(&mut self, device: &wgpu::Device, drawable: (u32, u32)) -> bool {
        if self.surface.as_ref().is_some_and(|surface| surface.drawable == drawable) {
            return false;
        }
        // Half-resolution street and near blur, quarter-resolution bloom. The
        // drops shrink the street further; more detail isn't visible through them.
        let half = HighwayScene::street_size(drawable.0, drawable.1);
        let quarter = HighwayScene::bloom_size(drawable.0, drawable.1);
        let count = sizes(half, STREET_SIZES);
        let sharp = texture(device, "Highway street", LIGHT_FORMAT, half, count);
        let soft = texture(device, "Highway near blur", LIGHT_FORMAT, half, count);
        let bloom = texture(device, "Highway far blur", LIGHT_FORMAT, quarter, 1);
        let sampler = wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::Sampler(&self.sampler) };
        let smaller = |picture: &wgpu::Texture| -> Vec<Halving> {
            (1..count).map(|size| Halving {
                into: level(picture, size),
                from: device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("Highway halve"),
                    layout: &self.halve.get_bind_group_layout(0),
                    entries: &[wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&level(picture, size - 1)) }, sampler.clone()],
                }),
            }).collect()
        };
        let blur = |uniforms: &wgpu::Buffer, picture: &wgpu::TextureView, label| device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout: &self.defocus.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 1, resource: uniforms.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(picture) },
                sampler.clone(),
            ],
        });
        let whole = |picture: &wgpu::Texture| picture.create_view(&Default::default());
        let (every_sharp, every_soft, bloom_view) = (whole(&sharp), whole(&soft), whole(&bloom));
        let pane = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Highway pane"),
            layout: &self.pane.get_bind_group_layout(0),
            entries: &[
                sampler.clone(),
                wgpu::BindGroupEntry { binding: 4, resource: self.pane_uniforms.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&every_sharp) },
                wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::TextureView(&every_soft) },
                wgpu::BindGroupEntry { binding: 7, resource: wgpu::BindingResource::TextureView(&bloom_view) },
            ],
        });
        self.surface = Some(Street {
            drawable,
            bytes: 2 * bytes(LIGHT_FORMAT, half, count) + bytes(LIGHT_FORMAT, quarter, 1),
            sharp: level(&sharp, 0),
            soft: level(&soft, 0),
            sharp_smaller: smaller(&sharp),
            soft_smaller: smaller(&soft),
            near: blur(&self.near_uniforms, &every_sharp, "Highway near blur"),
            far: blur(&self.far_uniforms, &every_soft, "Highway far blur"),
            pane,
            bloom: bloom_view,
        });
        true
    }

    /// The street sharp, then out of focus twice. Each blur reads a smaller copy
    /// of its picture, made by `halve_fragment` after the pass that drew it,
    /// where the Mac has Metal make them.
    pub(crate) fn encode_street(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, scene: &HighwayScene) {
        let Some(surface) = &self.surface else { return };
        queue.write_buffer(&self.street_uniforms, 0, bytemuck::bytes_of(&scene.street));
        queue.write_buffer(&self.near_uniforms, 0, bytemuck::bytes_of(&scene.near));
        queue.write_buffer(&self.far_uniforms, 0, bytemuck::bytes_of(&scene.far));
        fill(encoder, &surface.sharp, &self.street, &self.scene, "Highway street");
        for step in &surface.sharp_smaller {
            fill(encoder, &step.into, &self.halve, &step.from, "Highway street, halved");
        }
        fill(encoder, &surface.soft, &self.defocus, &surface.near, "Highway near blur");
        for step in &surface.soft_smaller {
            fill(encoder, &step.into, &self.halve, &step.from, "Highway near blur, halved");
        }
        fill(encoder, &surface.bloom, &self.defocus, &surface.far, "Highway far blur");
    }

    /// Rain's pane over the street as last drawn.
    pub(crate) fn encode_pane(&self, queue: &wgpu::Queue, encoder: &mut wgpu::CommandEncoder, target: &wgpu::TextureView, pane: &RainPaneUniforms) {
        let Some(surface) = &self.surface else { return };
        queue.write_buffer(&self.pane_uniforms, 0, bytemuck::bytes_of(pane));
        fill(encoder, target, &self.pane, &surface.pane, "Highway pane");
    }
}
