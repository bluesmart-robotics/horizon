//! Passages seen through, as Immersive Portals draws its portals (this fork): for each opening
//! the game hands over (`Renderer::set_portal_openings`) near the camera and facing it, the world
//! is drawn again from the camera carried through the passage (`world_views`), clipped at the far
//! side's plane, and that picture is laid on the opening in the frame (`draw_portals`), through the
//! frame's depth so that what stands before the opening hides it.
//!
//! The view sees exactly what the screen would see through the opening: same yaw (turned with the
//! passage), pitch, field of view and size, so its picture lines up with the screen pixel for
//! pixel. A scaled passage carries the camera scaled too; with the same field of view, the far
//! side's world, scale times bigger or smaller, fills the opening as it should.
//!
//! Not yet: an opening into another level (its level is not drawn in views yet, so nothing is
//! laid on it), openings seen through openings (no recursion), particles, weather and the hand in
//! the picture (world views leave them out).

use super::Renderer;
use crate::render_views::WorldView;
use glam::{DVec3, Mat4, Vec3};
use wgpu::util::DeviceExt as _;

/// The bit that marks a world view as an opening's, out of the way of the mods' ids.
pub const PORTAL_VIEW_BIT: u64 = 1 << 62;
/// The openings drawn through in one frame at most, nearest first.
pub const MAX_PORTALS: usize = 3;
/// How far from the camera an opening is drawn through, in blocks.
pub const PORTAL_RANGE: f64 = 96.0;

/// An opening the game holds (a passage its server told it of), as the renderer needs it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PortalOpening {
    /// The passage's number.
    pub id: u64,
    /// The opening's centre, its two unit axes and its size along them.
    pub origin: DVec3,
    pub axis_w: DVec3,
    pub axis_h: DVec3,
    pub width: f64,
    pub height: f64,
    /// Where the centre comes out, the clockwise quarter turns about the vertical axis (0 to
    /// 3, a clockwise quarter takes south to west) and how much bigger the far side is.
    pub destination: DVec3,
    pub quarter_turns: u8,
    pub scale: f64,
    /// It leads into another level, which views cannot draw yet.
    pub far_level: bool,
}

impl PortalOpening {
    /// `v` turned with the passage, then scaled.
    pub fn carry_motion(&self, v: DVec3) -> DVec3 {
        let t = match self.quarter_turns & 3 {
            1 => DVec3::new(-v.z, v.y, v.x),
            2 => DVec3::new(-v.x, v.y, -v.z),
            3 => DVec3::new(v.z, v.y, -v.x),
            _ => v,
        };
        t * self.scale
    }
    /// Where `point` comes out.
    pub fn carry_point(&self, point: DVec3) -> DVec3 {
        self.destination + self.carry_motion(point - self.origin)
    }
    /// The yaw the passage adds, in degrees.
    pub fn yaw_turn(&self) -> f32 {
        f32::from(self.quarter_turns & 3) * 90.0
    }
    /// The opening's corners in the world.
    pub fn corners(&self) -> [DVec3; 4] {
        let (w, h) = (
            self.axis_w * self.width / 2.0,
            self.axis_h * self.height / 2.0,
        );
        let o = self.origin;
        [o - w - h, o + w - h, o + w + h, o - w + h]
    }
    /// The opening's unit normal pointing to `camera`'s side, and the camera's distance
    /// to its plane; None for a camera on the plane.
    fn facing(&self, camera: DVec3) -> Option<(DVec3, f64)> {
        let n = self.axis_w.cross(self.axis_h).normalize_or_zero();
        let side = n.dot(camera - self.origin);
        (side.abs() > 1e-4 && n != DVec3::ZERO).then(|| (n * side.signum(), side.abs()))
    }
    /// The view through the opening from `camera` looking at `yaw`, `pitch`, `fov` into a target
    /// of `size`, numbered `id`: the camera carried through, turned with the passage, drawing only
    /// what lies past the far side's plane. None for a camera on the opening's plane or a far
    /// level.
    pub fn view(
        &self,
        id: u64,
        camera: DVec3,
        [yaw, pitch, fov]: [f32; 3],
        size: [u32; 2],
    ) -> Option<WorldView> {
        if self.far_level {
            return None;
        }
        let (toward_camera, _) = self.facing(camera)?;
        let eye = self.carry_point(camera);
        // Past the opening, as it comes out: the far side's plane, facing away from the eye.
        let beyond = self.carry_motion(-toward_camera).normalize_or_zero();
        let d = -beyond.dot(self.destination);
        // The eye is behind it by its distance to the opening, scaled: a hair less, so a
        // camera that touches the plane is still behind it.
        let plane = [beyond.x, beyond.y, beyond.z, d - 1e-3 * self.scale];
        let view = WorldView::new(
            id | PORTAL_VIEW_BIT,
            eye,
            yaw + self.yaw_turn(),
            pitch,
            fov,
            size,
        );
        Some(view.with_clip_plane(plane))
    }
}

/// The openings this frame is drawn through: the game's, and those it asked views for.
#[derive(Default)]
pub(super) struct Portals {
    openings: Vec<PortalOpening>,
    /// This frame's: the view's id and the opening's corners.
    asked: Vec<(u64, [DVec3; 4])>,
    pipeline: Option<(wgpu::TextureFormat, bool, wgpu::RenderPipeline)>,
    layout: Option<wgpu::BindGroupLayout>,
}

impl Portals {
    /// Whether any opening is held: the frame keeps its depth for `draw_portals`.
    pub fn any(&self) -> bool {
        !self.openings.is_empty()
    }
    /// The views to ask for from `camera` (`[yaw, pitch, fov]`) into targets of `size`: the
    /// nearest openings within `PORTAL_RANGE` that face the camera and lie in front of it, at
    /// most `MAX_PORTALS`. Remembered for `draw_portals`.
    pub fn views(&mut self, camera: DVec3, look: [f32; 3], size: [u32; 2]) -> Vec<WorldView> {
        self.asked.clear();
        if self.openings.is_empty() || size[0] == 0 || size[1] == 0 {
            return Vec::new();
        }
        let forward = look_direction(look[0], look[1]);
        let mut near: Vec<(f64, &PortalOpening)> = self
            .openings
            .iter()
            .filter(|o| !o.far_level)
            .filter_map(|o| {
                let distance = o.origin.distance(camera);
                if distance > PORTAL_RANGE {
                    return None;
                }
                // Some corner, or the centre, in front of the camera.
                let ahead = o
                    .corners()
                    .into_iter()
                    .chain([o.origin])
                    .any(|c| (c - camera).dot(forward) > 0.0);
                (ahead && o.facing(camera).is_some()).then_some((distance, o))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut views = Vec::new();
        for (_, o) in near.into_iter().take(MAX_PORTALS) {
            if let Some(view) = o.view(o.id, camera, look, size) {
                self.asked.push((view.id, o.corners()));
                views.push(view);
            }
        }
        views
    }
}

/// The unit direction the camera looks at `yaw`, `pitch` in degrees (yaw 0 south, +z; pitch
/// positive down), as vanilla's `Entity.calculateViewVector`.
fn look_direction(yaw: f32, pitch: f32) -> DVec3 {
    let (yaw, pitch) = (f64::from(yaw).to_radians(), f64::from(pitch).to_radians());
    DVec3::new(
        -yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    )
}

const SHADER: &str = r#"
struct Uniforms {
    view_proj: mat4x4<f32>,
    // xy: the view's pixels for one of the target's
    scale: vec4<f32>,
}
@group(0) @binding(0) var<uniform> u: Uniforms;
@group(0) @binding(1) var picture: texture_2d<f32>;

@vertex
fn vs_portal(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return u.view_proj * vec4<f32>(position, 1.0);
}

@fragment
fn fs_portal(@builtin(position) at: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<i32>(textureDimensions(picture));
    let xy = clamp(vec2<i32>(at.xy * u.scale.xy), vec2<i32>(0, 0), size - vec2<i32>(1, 1));
    return vec4<f32>(textureLoad(picture, xy, 0).rgb, 1.0);
}
"#;

/// A frame's opening for `draw_portals`.
pub(super) struct PortalTarget<'a> {
    pub encoder: &'a mut wgpu::CommandEncoder,
    pub color_view: &'a wgpu::TextureView,
    pub color_format: wgpu::TextureFormat,
    pub size: [u32; 2],
    /// The frame's depth, when it is single-sampled and of the frame's size.
    pub depth: Option<&'a wgpu::TextureView>,
    /// Camera-relative world to clip space, as the world was drawn.
    pub view_proj: Mat4,
    pub camera: DVec3,
}

impl Renderer {
    /// The openings the game holds this frame (the passages of the player's level).
    pub fn set_portal_openings(&mut self, openings: Vec<PortalOpening>) {
        self.portals.openings = openings;
    }

    /// Lays each opening asked for this frame onto the frame: its quad, through the frame's
    /// depth, showing its view's picture where the screen sees the opening.
    pub(super) fn draw_portals(&mut self, target: PortalTarget<'_>) {
        if self.portals.asked.is_empty() {
            return;
        }
        let with_depth = target.depth.is_some();
        self.portal_pipeline(target.color_format, with_depth);
        let Some((_, _, pipeline)) = self.portals.pipeline.as_ref() else {
            return;
        };
        let Some(layout) = self.portals.layout.as_ref() else {
            return;
        };
        let mut draws = Vec::new();
        for (id, corners) in &self.portals.asked {
            let Some((picture, picture_size)) = self.world_views.target_picture(*id) else {
                continue;
            };
            let rel = corners.map(|c| (c - target.camera).as_vec3());
            let quad: [Vec3; 6] = [rel[0], rel[1], rel[2], rel[0], rel[2], rel[3]];
            let vertices = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Portal opening"),
                    contents: bytemuck::cast_slice(&quad.map(|v| v.to_array())),
                    usage: wgpu::BufferUsages::VERTEX,
                });
            let mut uniforms = [0f32; 20];
            uniforms[..16].copy_from_slice(&target.view_proj.to_cols_array());
            uniforms[16] = picture_size[0] as f32 / target.size[0].max(1) as f32;
            uniforms[17] = picture_size[1] as f32 / target.size[1].max(1) as f32;
            let buffer = self
                .device
                .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("Portal opening uniforms"),
                    contents: bytemuck::cast_slice(&uniforms),
                    usage: wgpu::BufferUsages::UNIFORM,
                });
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("Portal opening"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(picture),
                    },
                ],
            });
            draws.push((vertices, group));
        }
        if draws.is_empty() {
            return;
        }
        let mut pass = target
            .encoder
            .begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Portal openings"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.color_view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: target.depth.map(|view| {
                    wgpu::RenderPassDepthStencilAttachment {
                        view,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        }),
                        stencil_ops: None,
                    }
                }),
                ..Default::default()
            });
        pass.set_pipeline(pipeline);
        for (vertices, group) in &draws {
            pass.set_bind_group(0, group, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.draw(0..6, 0..1);
        }
    }

    /// The pipeline that lays an opening on a target of `format`, through the frame's depth
    /// (`with_depth`: reversed, nearer is greater, not written) or without it.
    fn portal_pipeline(&mut self, format: wgpu::TextureFormat, with_depth: bool) {
        if self
            .portals
            .pipeline
            .as_ref()
            .is_some_and(|(f, d, _)| *f == format && *d == with_depth)
        {
            return;
        }
        let layout = self.portals.layout.get_or_insert_with(|| {
            self.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("Portal opening"),
                    entries: &[
                        wgpu::BindGroupLayoutEntry {
                            binding: 0,
                            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                        wgpu::BindGroupLayoutEntry {
                            binding: 1,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Texture {
                                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                                view_dimension: wgpu::TextureViewDimension::D2,
                                multisampled: false,
                            },
                            count: None,
                        },
                    ],
                })
        });
        let shader = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("Portal opening"),
                source: wgpu::ShaderSource::Wgsl(SHADER.into()),
            });
        let pipeline_layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Portal opening"),
                bind_group_layouts: &[Some(&*layout)],
                ..Default::default()
            });
        let pipeline = self
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Portal opening"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_portal"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 12,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3],
                    })],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: with_depth.then(|| wgpu::DepthStencilState {
                    format: wgpu::TextureFormat::Depth32Float,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_portal"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        self.portals.pipeline = Some((format, with_depth, pipeline));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A doorway at the origin facing north and south, leading 100 blocks east, turned a
    /// clockwise quarter, twice as big.
    fn doorway() -> PortalOpening {
        PortalOpening {
            id: 7,
            origin: DVec3::new(0.5, 65.5, 0.0),
            axis_w: DVec3::X,
            axis_h: DVec3::Y,
            width: 2.0,
            height: 3.0,
            destination: DVec3::new(100.5, 65.5, 0.0),
            quarter_turns: 1,
            scale: 2.0,
            far_level: false,
        }
    }

    /// A camera 4 blocks north of the doorway looking south comes out, turned a clockwise
    /// quarter (north, -z, becomes east, +x) and twice as far: 8 blocks east of the far side,
    /// looking west (yaw 90). It is behind the far plane, which faces west.
    #[test]
    fn the_camera_comes_out_turned_and_scaled_behind_the_far_plane() {
        let o = doorway();
        let camera = DVec3::new(0.5, 65.5, -4.0);
        let view = o.view(7, camera, [0.0, 0.0, 70.0], [320, 180]).unwrap();
        assert_eq!(view.id, 7 | PORTAL_VIEW_BIT);
        assert!(view.camera.abs_diff_eq(DVec3::new(108.5, 65.5, 0.0), 1e-9));
        assert_eq!(view.yaw, 90.0);
        let [x, y, z, d] = view.clip_plane.unwrap();
        assert!(DVec3::new(x, y, z).abs_diff_eq(DVec3::NEG_X, 1e-9));
        let side = |p: DVec3| x * p.x + y * p.y + z * p.z + d;
        assert!(side(view.camera) < 0.0, "the eye is behind the far plane");
        assert!(
            side(DVec3::new(90.0, 65.5, 0.0)) > 0.0,
            "west of it is drawn"
        );
    }

    /// Only openings in range, in front of the camera and of its own level are asked for,
    /// nearest first, at most three.
    #[test]
    fn the_nearest_openings_in_front_are_asked_for() {
        let mut portals = Portals::default();
        let at = |id, z: f64| PortalOpening {
            id,
            origin: DVec3::new(0.5, 65.5, z),
            ..doorway()
        };
        portals.openings = vec![
            at(1, 20.0),
            at(2, 10.0),
            at(3, -10.0), // behind the camera, which looks south
            at(4, 200.0), // out of range
            PortalOpening {
                far_level: true,
                ..at(5, 5.0)
            },
            at(6, 30.0),
            at(8, 40.0),
        ];
        let views = portals.views(DVec3::new(0.5, 65.5, 0.0), [0.0, 0.0, 70.0], [64, 64]);
        let ids: Vec<_> = views.iter().map(|v| v.id & !PORTAL_VIEW_BIT).collect();
        assert_eq!(ids, [2, 1, 6]);
    }
}
