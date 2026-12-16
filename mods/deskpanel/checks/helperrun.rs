//! Runs the deskpanel draw helper, unmodified, on a real wgpu device and reads the
//! frame back. `WorldDrawn` here has the fields of the game's that the helper reads.
use glam::{DVec3, Mat4};
use mod_render::render::wgpu;

pub struct WorldDrawn<'a> {
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub color_view: &'a wgpu::TextureView,
    pub color_format: wgpu::TextureFormat,
    pub size: [u32; 2],
    pub depth: &'a wgpu::TextureView,
    pub depth_size: [u32; 2],
    pub jittered: Mat4,
    pub camera: DVec3,
}

include!("../../../mods/deskpanel/src/mixins/world_drawn.rs");

const SIDE: u32 = 256;
const GREY: [u8; 4] = [128, 128, 128, 255];

/// One frame: the target cleared to grey, the depth to `depth` at `depth_side` texels a side,
/// then the helper. The frame's pixels, RGBA.
fn frame(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    format: wgpu::TextureFormat,
    depth: f32,
    depth_side: u32,
) -> Vec<[u8; 4]> {
    let extent = |side| wgpu::Extent3d {
        width: side,
        height: side,
        depth_or_array_layers: 1,
    };
    let texture = |format, side, usage| {
        device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: extent(side),
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
    };
    let color = texture(
        format,
        SIDE,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );
    let depth_texture = texture(
        wgpu::TextureFormat::Depth32Float,
        depth_side,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
    );
    let color_view = color.create_view(&Default::default());
    let depth_view = depth_texture.create_view(&Default::default());
    let mut encoder = device.create_command_encoder(&Default::default());
    // 0.5 in linear light is 188 in an sRGB target; give each format the value that reads 128.
    let grey = if format.is_srgb() {
        0.2158605
    } else {
        128.0 / 255.0
    };
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view: &color_view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color {
                    r: grey,
                    g: grey,
                    b: grey,
                    a: 1.0,
                }),
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: None,
        color_attachments: &[],
        depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
            view: &depth_view,
            depth_ops: Some(wgpu::Operations {
                load: wgpu::LoadOp::Clear(depth),
                store: wgpu::StoreOp::Store,
            }),
            stencil_ops: None,
        }),
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    // The camera at the origin looking north (-Z), a reversed, infinite projection as the
    // game's: 90 degrees of view.
    deskpanel_world_drawn(&mut WorldDrawn {
        device,
        queue,
        encoder: &mut encoder,
        color_view: &color_view,
        color_format: format,
        size: [SIDE, SIDE],
        depth: &depth_view,
        depth_size: [depth_side, depth_side],
        jittered: Mat4::perspective_infinite_reverse_rh(std::f32::consts::FRAC_PI_2, 1.0, 0.05),
        camera: DVec3::new(100.0, 64.0, -30.0),
    });
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: u64::from(SIDE * SIDE * 4),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &color,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(SIDE * 4),
                rows_per_image: Some(SIDE),
            },
        },
        extent(SIDE),
    );
    queue.submit([encoder.finish()]);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, |result| result.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let bytes = buffer.slice(..).get_mapped_range().unwrap().to_vec();
    bytes
        .chunks_exact(4)
        .map(|p| {
            // A BGRA target reads back blue first.
            if matches!(
                format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
            ) {
                [p[2], p[1], p[0], p[3]]
            } else {
                [p[0], p[1], p[2], p[3]]
            }
        })
        .collect()
}

fn near(got: [u8; 4], want: [u8; 4]) -> bool {
    (0..4).all(|i| got[i].abs_diff(want[i]) <= 3)
}

fn main() {
    let instance = wgpu::Instance::default();
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
        .expect("a GPU adapter (lavapipe will do)");
    println!("adapter: {:?}", adapter.get_info().name);
    let (device, queue) =
        pollster::block_on(adapter.request_device(&Default::default())).expect("device");
    device.on_uncaptured_error(std::sync::Arc::new(|error| panic!("wgpu: {error}")));

    // A 2 x 2 window: red and green on top, blue and white below (bytes are B, G, R, unused).
    let picture = [
        [0u8, 0, 255, 0],
        [0, 255, 0, 0],
        [255, 0, 0, 0],
        [255, 255, 255, 0],
    ]
    .concat();
    // The player stood at the camera's place looking north: the panel is 3 blocks north, 4 wide.
    let camera = [100.0, 64.0, -30.0];
    let panel = deskpanel::panel::Panel::facing(camera, 180.0, 3.0, 4.0);
    deskpanel::shared::show("test", panel);
    let generation = deskpanel::shared::target().unwrap().generation;

    let at = |pixels: &[[u8; 4]], x: u32, y: u32| pixels[(y * SIDE + x) as usize];
    let mut failures = Vec::new();
    let mut expect = |what: String, got: [u8; 4], want: [u8; 4]| {
        let ok = near(got, want);
        println!(
            "  {} {what}: {got:?} (want {want:?})",
            if ok { "ok  " } else { "FAIL" }
        );
        if !ok {
            failures.push(what);
        }
    };

    // Before the first picture, nothing is drawn.
    let pixels = frame(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        0.0,
        SIDE,
    );
    expect("no picture yet, centre".into(), at(&pixels, 128, 128), GREY);

    deskpanel::shared::publish(generation, 2, 2, picture.clone());
    for (format, depth_side) in [
        // An sRGB target, a linear 8-bit one, the HDR float path's nearest stand-in for readback
        // (BGRA), and a depth kept at half the frame's resolution.
        (wgpu::TextureFormat::Rgba8UnormSrgb, SIDE),
        (wgpu::TextureFormat::Rgba8Unorm, SIDE),
        (wgpu::TextureFormat::Bgra8UnormSrgb, SIDE / 2),
    ] {
        println!("{format:?}, depth {depth_side}:");
        // Nothing in front (the sky's depth, 0): the panel covers the middle two thirds, each
        // quarter in its colour, the picture's top left at the player's top left.
        let pixels = frame(&device, &queue, format, 0.0, depth_side);
        expect(
            "top left is red".into(),
            at(&pixels, 70, 70),
            [255, 0, 0, 255],
        );
        expect(
            "top right is green".into(),
            at(&pixels, 186, 70),
            [0, 255, 0, 255],
        );
        expect(
            "bottom left is blue".into(),
            at(&pixels, 70, 186),
            [0, 0, 255, 255],
        );
        expect(
            "bottom right is white".into(),
            at(&pixels, 186, 186),
            [255, 255, 255, 255],
        );
        expect("outside the panel".into(), at(&pixels, 12, 128), GREY);
        expect("above the panel".into(), at(&pixels, 128, 12), GREY);
        // A wall right in front of the camera (depth 1 is the nearest): the panel is hidden.
        let pixels = frame(&device, &queue, format, 1.0, depth_side);
        expect("behind a wall".into(), at(&pixels, 70, 70), GREY);
        expect("behind a wall, centre".into(), at(&pixels, 128, 128), GREY);
    }

    // The window was resized and repainted: a 1 x 1 green picture, a square panel still.
    deskpanel::shared::publish(generation, 1, 1, vec![0, 255, 0, 0]);
    let pixels = frame(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        0.0,
        SIDE,
    );
    expect(
        "a new picture replaces the old".into(),
        at(&pixels, 70, 70),
        [0, 255, 0, 255],
    );

    // Hidden: nothing more is drawn.
    deskpanel::shared::hide();
    let pixels = frame(
        &device,
        &queue,
        wgpu::TextureFormat::Rgba8UnormSrgb,
        0.0,
        SIDE,
    );
    expect("hidden".into(), at(&pixels, 128, 128), GREY);

    assert!(failures.is_empty(), "failed: {failures:?}");
    println!("all good");
}
