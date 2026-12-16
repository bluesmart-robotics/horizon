fn deskpanel_world_drawn(world: &mut WorldDrawn<'_>) {
    // Runs at the start of `mod_render::render::world_drawn`, on the render thread, once the
    // world is drawn and before the hand and the HUD: draws the window's newest picture on the
    // panel's quad, over the frame, hidden where the world is nearer.
    //
    // This one function is all of the mod that touches the GPU. It is compiled inside the game's
    // render crate, so `wgpu` here is the game's own; the mod's crate only hands over plain data
    // (`deskpanel::shared`) and keeps this function's GPU objects between frames as a box.
    struct Gpu {
        format: wgpu::TextureFormat,
        pipeline: wgpu::RenderPipeline,
        layout: wgpu::BindGroupLayout,
        sampler: wgpu::Sampler,
        uniforms: wgpu::Buffer,
        /// The picture's texture, its size and the serial of the picture it holds.
        picture: Option<(wgpu::Texture, wgpu::TextureView, [u32; 2], u64)>,
    }

    const SHADER: &str = r#"
struct Panel {
    // Clip-space corners: top left, bottom left, bottom right, top right.
    corners: array<vec4<f32>, 4>,
    // Depth texels per pixel of the frame, then whether to gamma-encode, then padding.
    depth_scale: vec2<f32>,
    encode: f32,
    unused: f32,
};
@group(0) @binding(0) var<uniform> panel: Panel;
@group(0) @binding(1) var picture: texture_2d<f32>;
@group(0) @binding(2) var picture_sampler: sampler;
@group(0) @binding(3) var scene_depth: texture_depth_2d;

struct Corner {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Corner {
    // A strip: top left, bottom left, top right, bottom right.
    var order = array<u32, 4>(0u, 1u, 3u, 2u);
    var uvs = array<vec2<f32>, 4>(
        vec2<f32>(0.0, 0.0), vec2<f32>(0.0, 1.0), vec2<f32>(1.0, 1.0), vec2<f32>(1.0, 0.0));
    let corner = order[index];
    var out: Corner;
    out.position = panel.corners[corner];
    out.uv = uvs[corner];
    return out;
}

@fragment
fn fragment(in: Corner) -> @location(0) vec4<f32> {
    var colour = textureSample(picture, picture_sampler, in.uv).rgb;
    // The world's depth is reversed: greater is nearer. A nearer world surface hides the panel.
    let behind = textureLoad(scene_depth, vec2<i32>(in.position.xy * panel.depth_scale), 0);
    if (behind > in.position.z) {
        discard;
    }
    if (panel.encode > 0.5) {
        colour = pow(colour, vec3<f32>(1.0 / 2.2));
    }
    return vec4<f32>(colour, 1.0);
}
"#;

    let Some((corners, frame)) = ::deskpanel::shared::drawn() else {
        return;
    };
    let mut slot = ::deskpanel::shared::gpu();
    // Another format (HDR turned on or off): the pipeline is made again.
    if slot
        .as_ref()
        .and_then(|kept| kept.downcast_ref::<Gpu>())
        .is_none_or(|gpu| gpu.format != world.color_format)
    {
        let device = world.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("deskpanel"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty,
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("deskpanel"),
            entries: &[
                entry(
                    0,
                    wgpu::ShaderStages::VERTEX_FRAGMENT,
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
                entry(
                    3,
                    wgpu::ShaderStages::FRAGMENT,
                    wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Depth,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                ),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("deskpanel"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("deskpanel"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vertex"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                // Seen from both sides.
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fragment"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: world.color_format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("deskpanel"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("deskpanel"),
            size: 80,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        *slot = Some(Box::new(Gpu {
            format: world.color_format,
            pipeline,
            layout,
            sampler,
            uniforms,
            picture: None,
        }));
    }
    let Some(gpu) = slot.as_mut().and_then(|kept| kept.downcast_mut::<Gpu>()) else {
        return;
    };

    // A new picture: a texture of its size, made again when the window was resized.
    let size = [frame.width, frame.height];
    if gpu.picture.as_ref().is_none_or(|kept| kept.2 != size) {
        let texture = world.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("deskpanel picture"),
            size: wgpu::Extent3d {
                width: frame.width,
                height: frame.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // The desktop's pixels are gamma-encoded: sampling gives linear light.
            format: wgpu::TextureFormat::Bgra8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        gpu.picture = Some((texture, view, size, 0));
    }
    let Some((texture, view, _, serial)) = gpu.picture.as_mut() else {
        return;
    };
    if *serial != frame.serial {
        world.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &frame.bgra,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(frame.width * 4),
                rows_per_image: Some(frame.height),
            },
            wgpu::Extent3d {
                width: frame.width,
                height: frame.height,
                depth_or_array_layers: 1,
            },
        );
        *serial = frame.serial;
    }

    // The corners in clip space, with the jitter the world was drawn with so the depth matches.
    let mut bytes = Vec::with_capacity(80);
    for corner in corners {
        let x = (corner[0] - world.camera.x) as f32;
        let y = (corner[1] - world.camera.y) as f32;
        let z = (corner[2] - world.camera.z) as f32;
        let m = world.jittered;
        let clip = m.x_axis * x + m.y_axis * y + m.z_axis * z + m.w_axis;
        for value in clip.to_array() {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    // A float or sRGB target takes linear light; any other one stores gamma-encoded values.
    let linear = world.color_format.is_srgb()
        || matches!(
            world.color_format,
            wgpu::TextureFormat::Rgba16Float
                | wgpu::TextureFormat::Rgba32Float
                | wgpu::TextureFormat::Rg11b10Ufloat
        );
    let width = world.size[0].max(1) as f32;
    let height = world.size[1].max(1) as f32;
    for value in [
        world.depth_size[0] as f32 / width,
        world.depth_size[1] as f32 / height,
        if linear { 0.0 } else { 1.0 },
        0.0,
    ] {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    world.queue.write_buffer(&gpu.uniforms, 0, &bytes);

    // The depth view is the frame's own, so the bind group is made each frame.
    let bind_group = world.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("deskpanel"),
        layout: &gpu.layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: gpu.uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(&gpu.sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(world.depth),
            },
        ],
    });
    let mut pass = world
        .encoder
        .begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("deskpanel"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: world.color_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_pipeline(&gpu.pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.draw(0..4, 0..1);
}
