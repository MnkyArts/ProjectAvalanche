use bevy::anti_alias::smaa::SmaaInfoUniform;
use bevy::asset::{LoadState, RenderAssetUsages};
use bevy::image::ImageLoaderSettings;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{sampler, texture_2d, uniform_buffer};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::texture::GpuImage;
use bevy::shader::{Shader, ShaderCacheError, ShaderDefVal};
use ssx_assets::port_options::AntiAliasing;

use super::PostLevels;
use crate::render::bind_cache::BindGroupCache;
use crate::render::buffers::QueuedUniform;

const SHADER: &str = "embedded://bevy_anti_alias/smaa/smaa.wesl";
const AREA_LUT: &str = "embedded://bevy_anti_alias/smaa/SMAAAreaLUT.ktx2";
const SEARCH_LUT: &str = "embedded://bevy_anti_alias/smaa/SMAASearchLUT.ktx2";
const EDGES_FORMAT: TextureFormat = TextureFormat::Rg8Unorm;
const STENCIL_FORMAT: TextureFormat = TextureFormat::Stencil8;
const WEIGHTS_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

const PRESETS: [AntiAliasing; 4] =
    [AntiAliasing::SmaaLow, AntiAliasing::SmaaMedium, AntiAliasing::SmaaHigh, AntiAliasing::SmaaUltra];

fn preset_index(a: AntiAliasing) -> Option<usize> {
    PRESETS.iter().position(|&p| p == a)
}

fn preset_defs(index: usize) -> Vec<ShaderDefVal> {
    let simple = |preset: &'static str| {
        vec![preset.into(), "SMAA_DISABLE_DIAG_DETECTION".into(), "SMAA_DISABLE_CORNER_DETECTION".into()]
    };
    match index {
        0 => simple("SMAA_PRESET_LOW"),
        1 => simple("SMAA_PRESET_MEDIUM"),
        2 => vec!["SMAA_PRESET_HIGH".into()],
        _ => vec!["SMAA_PRESET_ULTRA".into()],
    }
}

// PORT(choice): an SMAA preset's three pipelines are queued when it is first asked for (the Options are the hub's, so
// a pick compiles them in the menus, the start's level at the first frames), and the chain draws the level it has
// until they are compiled and the tables are on the GPU: a change in the Options leaves no frame without the scene or
// with a stale copy, and the levels not picked cost nothing. The console drew FXAA alone.
#[derive(Resource)]
pub(super) struct AntiAliasingDrawn(pub AntiAliasing);

impl Default for AntiAliasingDrawn {
    fn default() -> Self {
        AntiAliasingDrawn(AntiAliasing::Fxaa)
    }
}

// PORT(choice): SMAA is drawn as passes of the post chain in the FXAA's place, from the tone-mapped 8-bit frame
// (sqrt-encoded, near the gamma-space input SMAA's luma edge thresholds of 0.05 to 0.15 are set for) into the copy the
// composite reads, so the colour cube, the survival overlays, the TOPOGRID, the menus and the HUD come after it as
// they come after the FXAA. Bevy's own SMAA (the `Smaa` component on the camera) runs after the whole chain
// (`smaa.after(tonemapping)` in `Core3dSystems::PostProcess`) on the composite's linear HDR output, and is not used.
// The console drew FXAA 3.11 there (fxaa.fxo "Default") and had no SMAA.
#[derive(Resource)]
pub(super) struct SmaaPasses {
    shader: Handle<Shader>,
    area: Handle<Image>,
    search: Handle<Image>,
    sampler: Sampler,
    frame_layout: BindGroupLayoutDescriptor,
    edges_layout: BindGroupLayoutDescriptor,
    weights_layout: BindGroupLayoutDescriptor,
    blend_layout: BindGroupLayoutDescriptor,
    pipelines: [Option<[CachedRenderPipelineId; 3]>; 4],
    failed: [bool; 4],
}

pub(super) fn init(mut commands: Commands, device: Res<RenderDevice>, assets: Res<AssetServer>) {
    let table = |path: &'static str| {
        assets
            .load_builder()
            .with_settings(|s: &mut ImageLoaderSettings| {
                s.is_srgb = false;
                s.asset_usage = RenderAssetUsages::RENDER_WORLD;
            })
            .load::<Image>(path)
    };
    commands.insert_resource(SmaaPasses::new(&device, assets.load(SHADER), table(AREA_LUT), table(SEARCH_LUT)));
}

impl SmaaPasses {
    fn new(device: &RenderDevice, shader: Handle<Shader>, area: Handle<Image>, search: Handle<Image>) -> SmaaPasses {
        let float = TextureSampleType::Float { filterable: true };
        let frag = ShaderStages::FRAGMENT;
        let filtering = || sampler(SamplerBindingType::Filtering);
        SmaaPasses {
            shader,
            area,
            search,
            sampler: device.create_sampler(&SamplerDescriptor {
                label: Some("ssx_post_smaa"),
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                ..default()
            }),
            frame_layout: BindGroupLayoutDescriptor::new(
                "ssx_post_smaa_frame",
                &BindGroupLayoutEntries::sequential(
                    frag,
                    (
                        texture_2d(float),
                        uniform_buffer::<SmaaInfoUniform>(false).visibility(ShaderStages::VERTEX_FRAGMENT),
                    ),
                ),
            ),
            edges_layout: BindGroupLayoutDescriptor::new(
                "ssx_post_smaa_edges",
                &BindGroupLayoutEntries::sequential(frag, (filtering(),)),
            ),
            weights_layout: BindGroupLayoutDescriptor::new(
                "ssx_post_smaa_weights",
                &BindGroupLayoutEntries::sequential(
                    frag,
                    (texture_2d(float), filtering(), texture_2d(float), texture_2d(float)),
                ),
            ),
            blend_layout: BindGroupLayoutDescriptor::new(
                "ssx_post_smaa_blend",
                &BindGroupLayoutEntries::sequential(frag, (texture_2d(float), filtering())),
            ),
            pipelines: [None; 4],
            failed: [false; 4],
        }
    }

    fn queue(&self, cache: &PipelineCache, index: usize, frame_format: TextureFormat) -> [CachedRenderPipelineId; 3] {
        let name = ["low", "medium", "high", "ultra"][index];
        let stencil = |compare, op| DepthStencilState {
            format: STENCIL_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(CompareFunction::Always),
            stencil: StencilState {
                front: StencilFaceState { compare, fail_op: op, depth_fail_op: op, pass_op: op },
                back: StencilFaceState { compare, fail_op: op, depth_fail_op: op, pass_op: op },
                read_mask: 1,
                write_mask: 1,
            },
            bias: default(),
        };
        let queue = |pass: &str,
                     def: &'static str,
                     group: &BindGroupLayoutDescriptor,
                     (vertex, fragment): (&'static str, &'static str),
                     format,
                     depth_stencil| {
            let mut shader_defs: Vec<ShaderDefVal> = vec![def.into()];
            shader_defs.extend(preset_defs(index));
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some(format!("ssx_post_smaa_{pass}_{name}").into()),
                layout: vec![self.frame_layout.clone(), group.clone()],
                vertex: VertexState {
                    shader: self.shader.clone(),
                    shader_defs: shader_defs.clone(),
                    entry_point: Some(vertex.into()),
                    buffers: Vec::new(),
                    constants: Vec::new(),
                },
                fragment: Some(FragmentState {
                    shader: self.shader.clone(),
                    shader_defs,
                    entry_point: Some(fragment.into()),
                    targets: vec![Some(ColorTargetState { format, blend: None, write_mask: ColorWrites::ALL })],
                    constants: Vec::new(),
                }),
                depth_stencil,
                ..default()
            })
        };
        [
            queue(
                "edges",
                "SMAA_EDGE_DETECTION",
                &self.edges_layout,
                ("edge_detection_vertex_main", "luma_edge_detection_fragment_main"),
                EDGES_FORMAT,
                Some(stencil(CompareFunction::Always, StencilOperation::Replace)),
            ),
            queue(
                "weights",
                "SMAA_BLENDING_WEIGHT_CALCULATION",
                &self.weights_layout,
                ("blending_weight_calculation_vertex_main", "blending_weight_calculation_fragment_main"),
                WEIGHTS_FORMAT,
                Some(stencil(CompareFunction::Equal, StencilOperation::Keep)),
            ),
            queue(
                "blend",
                "SMAA_NEIGHBORHOOD_BLENDING",
                &self.blend_layout,
                ("neighborhood_blending_vertex_main", "neighborhood_blending_fragment_main"),
                frame_format,
                None,
            ),
        ]
    }

    fn ready(
        &mut self,
        index: usize,
        frame_format: TextureFormat,
        cache: &PipelineCache,
        images: &RenderAssets<GpuImage>,
        assets: &AssetServer,
    ) -> bool {
        if self.failed[index] {
            return false;
        }
        let failure =
            match (assets.load_state(&self.shader), assets.load_state(&self.area), assets.load_state(&self.search)) {
                (LoadState::Failed(e), _, _) => Some(format!("{SHADER}: {e}")),
                (_, LoadState::Failed(e), _) => Some(format!("{AREA_LUT}: {e}")),
                (_, _, LoadState::Failed(e)) => Some(format!("{SEARCH_LUT}: {e}")),
                (LoadState::Loaded, ..) => None,
                _ => return false,
            };
        let compiled = match failure {
            Some(e) => Err(e),
            None => self.compiled(index, frame_format, cache),
        };
        match compiled {
            Ok(compiled) => compiled && images.get(&self.area).is_some() && images.get(&self.search).is_some(),
            Err(e) => {
                warn!("post: SMAA {} cannot be drawn ({e}); the anti-aliasing drawn before stays", PRESETS[index]);
                self.failed[index] = true;
                false
            }
        }
    }

    fn compiled(&mut self, index: usize, frame_format: TextureFormat, cache: &PipelineCache) -> Result<bool, String> {
        let ids = match self.pipelines[index] {
            Some(ids) => ids,
            None => *self.pipelines[index].insert(self.queue(cache, index, frame_format)),
        };
        let mut compiled = true;
        for id in ids {
            compiled &= pipeline_ready(cache.get_render_pipeline_state(id))?;
        }
        Ok(compiled)
    }
}

fn pipeline_ready(state: &CachedPipelineState) -> Result<bool, String> {
    match state {
        CachedPipelineState::Ok(_) => Ok(true),
        CachedPipelineState::Queued | CachedPipelineState::Creating(_) => Ok(false),
        CachedPipelineState::Err(
            ShaderCacheError::ShaderNotLoaded(_) | ShaderCacheError::ShaderImportNotYetAvailable,
        ) => Ok(false),
        CachedPipelineState::Err(e) => Err(e.to_string()),
    }
}

pub(super) fn follow(
    levels: Option<Res<PostLevels>>,
    passes: Option<ResMut<SmaaPasses>>,
    cache: Res<PipelineCache>,
    images: Res<RenderAssets<GpuImage>>,
    assets: Res<AssetServer>,
    mut drawn: ResMut<AntiAliasingDrawn>,
) {
    let asked = levels.as_deref().copied().unwrap_or_default().anti_aliasing_asked();
    if asked == drawn.0 {
        return;
    }
    let ready = match (preset_index(asked), passes) {
        (None, _) => true,
        (Some(i), Some(mut passes)) => passes.ready(i, super::render::FRAME_FORMAT, &cache, &images, &assets),
        (Some(_), None) => false,
    };
    if ready {
        info!("post: anti-aliasing {asked} drawn ({} before)", drawn.0);
        drawn.0 = asked;
    }
}

pub(super) struct SmaaTargets {
    edges: TextureView,
    stencil: TextureView,
    weights: TextureView,
    info: QueuedUniform<SmaaInfoUniform>,
}

impl SmaaTargets {
    pub(super) fn new(device: &RenderDevice, queue: &RenderQueue, size: UVec2) -> SmaaTargets {
        let texture = |label: &'static str, format: TextureFormat, usage: TextureUsages| {
            device
                .create_texture(&TextureDescriptor {
                    label: Some(label),
                    size: Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&TextureViewDescriptor::default())
        };
        let sampled = TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
        let mut targets = SmaaTargets {
            edges: texture("ssx_post_smaa_edges", EDGES_FORMAT, sampled),
            stencil: texture("ssx_post_smaa_stencil", STENCIL_FORMAT, TextureUsages::RENDER_ATTACHMENT),
            weights: texture("ssx_post_smaa_weights", WEIGHTS_FORMAT, sampled),
            info: QueuedUniform::default(),
        };
        let s = size.as_vec2();
        let info = SmaaInfoUniform { rt_metrics: Vec4::new(1.0 / s.x, 1.0 / s.y, s.x, s.y) };
        targets.info.write(device, queue, "ssx_post_smaa_info", &info);
        targets
    }
}

pub(super) struct SmaaDraw {
    pipelines: [RenderPipeline; 3],
    frame: BindGroup,
    groups: [BindGroup; 3],
    edges: TextureView,
    stencil: TextureView,
    weights: TextureView,
}

impl SmaaPasses {
    pub(super) fn tables<'a>(&self, images: &'a RenderAssets<GpuImage>) -> Option<[&'a TextureView; 2]> {
        Some([&images.get(&self.area)?.texture_view, &images.get(&self.search)?.texture_view])
    }

    pub(super) fn prepare(
        &self,
        level: AntiAliasing,
        frame: &TextureView,
        targets: Option<&SmaaTargets>,
        (cache, [area, search]): (&PipelineCache, [&TextureView; 2]),
        device: &RenderDevice,
        binds: &mut BindGroupCache,
    ) -> Option<SmaaDraw> {
        let ids = self.pipelines[preset_index(level)?]?;
        let [edges_p, weights_p, blend_p] = ids.map(|id| cache.get_render_pipeline(id).cloned());
        let pipelines = [edges_p?, weights_p?, blend_p?];
        let t = targets?;
        let layout = |l: &BindGroupLayoutDescriptor| cache.get_bind_group_layout(l);
        let frame_group = binds.get(
            device,
            "ssx_post_smaa_frame",
            &layout(&self.frame_layout),
            &BindGroupEntries::sequential((frame, &t.info)),
        );
        let groups = [
            binds.get(
                device,
                "ssx_post_smaa_edges",
                &layout(&self.edges_layout),
                &BindGroupEntries::sequential((&self.sampler,)),
            ),
            binds.get(
                device,
                "ssx_post_smaa_weights",
                &layout(&self.weights_layout),
                &BindGroupEntries::sequential((&t.edges, &self.sampler, search, area)),
            ),
            binds.get(
                device,
                "ssx_post_smaa_blend",
                &layout(&self.blend_layout),
                &BindGroupEntries::sequential((&t.weights, &self.sampler)),
            ),
        ];
        Some(SmaaDraw {
            pipelines,
            frame: frame_group,
            groups,
            edges: t.edges.clone(),
            stencil: t.stencil.clone(),
            weights: t.weights.clone(),
        })
    }
}

impl SmaaDraw {
    pub(super) fn draw(&self, encoder: &mut CommandEncoder, destination: &TextureView) {
        let colour = |view| {
            [Some(RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: Operations { load: LoadOp::Clear(default()), store: StoreOp::Store },
            })]
        };
        let stencil = |load, store| RenderPassDepthStencilAttachment {
            view: &self.stencil,
            depth_ops: None,
            stencil_ops: Some(Operations { load, store }),
        };
        let passes = [
            ("ssx_post_smaa_edges", &self.edges, Some(stencil(LoadOp::Clear(0), StoreOp::Store))),
            ("ssx_post_smaa_weights", &self.weights, Some(stencil(LoadOp::Load, StoreOp::Discard))),
            ("ssx_post_smaa_blend", destination, None),
        ];
        for (((label, target, depth_stencil), pipeline), group) in
            passes.into_iter().zip(&self.pipelines).zip(&self.groups)
        {
            let stencilled = depth_stencil.is_some();
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some(label),
                color_attachments: &colour(target),
                depth_stencil_attachment: depth_stencil,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, &self.frame, &[]);
            pass.set_bind_group(1, group, &[]);
            if stencilled {
                pass.set_stencil_reference(1);
            }
            pass.draw(0..3, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::tasks::block_on;

    use super::*;

    #[test]
    fn a_pipeline_waiting_for_its_shader_is_on_its_way() {
        let waiting = CachedPipelineState::Err(ShaderCacheError::ShaderNotLoaded(AssetId::default()));
        assert_eq!(pipeline_ready(&waiting), Ok(false));
        let import = CachedPipelineState::Err(ShaderCacheError::ShaderImportNotYetAvailable);
        assert_eq!(pipeline_ready(&import), Ok(false));
        assert_eq!(pipeline_ready(&CachedPipelineState::Queued), Ok(false));
        let broken = CachedPipelineState::Err(ShaderCacheError::ProcessShaderError("no entry point".into()));
        assert!(pipeline_ready(&broken).is_err_and(|e| e.contains("no entry point")));
        let module = CachedPipelineState::Err(ShaderCacheError::CreateShaderModule("invalid".into()));
        assert!(pipeline_ready(&module).is_err());
    }

    #[test]
    fn each_smaa_choice_has_its_presets_defs() {
        let def = |d: &ShaderDefVal| match d {
            ShaderDefVal::Bool(name, true) => name.to_string(),
            other => panic!("{other:?}"),
        };
        let defs: Vec<Vec<String>> = (0..4).map(|i| preset_defs(i).iter().map(def).collect()).collect();
        let simple =
            |p: &str| vec![p.to_string(), "SMAA_DISABLE_DIAG_DETECTION".into(), "SMAA_DISABLE_CORNER_DETECTION".into()];
        assert_eq!(
            defs,
            [
                simple("SMAA_PRESET_LOW"),
                simple("SMAA_PRESET_MEDIUM"),
                vec!["SMAA_PRESET_HIGH".into()],
                vec!["SMAA_PRESET_ULTRA".into()]
            ]
        );
        for a in AntiAliasing::ALL {
            assert_eq!(preset_index(a).is_some(), a.smaa(), "{a:?}");
        }
        assert_eq!(PRESETS.map(|p| preset_index(p).unwrap()), [0, 1, 2, 3]);
    }

    fn bevys_shader() -> Shader {
        use bevy::render::RenderPlugin;
        use bevy::render::settings::{RenderCreation, WgpuSettings};
        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .build()
                .disable::<bevy::log::LogPlugin>()
                .disable::<bevy::winit::WinitPlugin>()
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: bevy::window::ExitCondition::DontExit,
                    ..default()
                })
                .set(RenderPlugin {
                    render_creation: RenderCreation::Automatic(Box::new(WgpuSettings { backends: None, ..default() })),
                    ..default()
                }),
        );
        app.finish();
        app.cleanup();
        let handle: Handle<Shader> = app.world().resource::<AssetServer>().load(SHADER);
        for _ in 0..10_000 {
            app.update();
            match app.world().resource::<AssetServer>().load_state(&handle) {
                LoadState::Loaded => break,
                LoadState::Failed(e) => panic!("{SHADER}: {e}"),
                _ => {}
            }
        }
        app.world().resource::<Assets<Shader>>().get(&handle).cloned().expect("Bevy's SMAA shader loaded")
    }

    fn card() -> (RenderDevice, RenderQueue) {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::NOOP,
            flags: wgpu::InstanceFlags::default(),
            memory_budget_thresholds: Default::default(),
            display: None,
            backend_options: wgpu::BackendOptions {
                noop: wgpu::NoopBackendOptions { enable: true, ..Default::default() },
                ..Default::default()
            },
        });
        let adapter =
            block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).expect("noop adapter");
        let (device, queue) =
            block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("noop device");
        (RenderDevice::from(device), RenderQueue::new(queue))
    }

    fn errors(device: &RenderDevice, make: impl FnOnce()) -> Option<String> {
        let scope = device.wgpu_device().push_error_scope(wgpu::ErrorFilter::Validation);
        make();
        block_on(scope.pop()).map(|e| e.to_string())
    }

    fn texture(device: &RenderDevice, size: UVec2, format: TextureFormat, usage: TextureUsages) -> TextureView {
        device
            .create_texture(&TextureDescriptor {
                label: None,
                size: Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
            })
            .create_view(&TextureViewDescriptor::default())
    }

    #[test]
    fn a_presets_passes_compile_and_draw_once_asked_for() {
        let (device, queue) = card();
        let mut cache = PipelineCache::new(device.clone(), true);
        let mut shaders = Assets::<Shader>::default();
        let shader = shaders.add(bevys_shader());
        for (id, s) in shaders.iter() {
            cache.set_shader(id, s.clone());
        }
        let mut passes = SmaaPasses::new(&device, shader, Handle::default(), Handle::default());
        let format = super::super::render::FRAME_FORMAT;
        let size = UVec2::new(64, 36);
        let sampled = TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
        let (frame, frame_aa) = (texture(&device, size, format, sampled), texture(&device, size, format, sampled));
        let area = texture(&device, UVec2::new(160, 560), TextureFormat::Rg8Unorm, TextureUsages::TEXTURE_BINDING);
        let search = texture(&device, UVec2::new(64, 16), TextureFormat::R8Unorm, TextureUsages::TEXTURE_BINDING);
        let targets = SmaaTargets::new(&device, &queue, size);
        let mut binds = BindGroupCache::default();
        for (i, level) in PRESETS.into_iter().enumerate() {
            assert_eq!(passes.compiled(i, format, &cache), Ok(false), "{level}: queued, not compiled");
            assert_eq!(passes.pipelines.iter().flatten().count(), i + 1, "{level}: only the presets asked for");
            assert!(
                passes
                    .prepare(level, &frame, Some(&targets), (&cache, [&area, &search]), &device, &mut binds)
                    .is_none()
            );
            let made = errors(&device, || {
                cache.process_queue();
                cache.process_queue();
            });
            assert_eq!((made, passes.compiled(i, format, &cache)), (None, Ok(true)), "{level}");
            let drawn = errors(&device, || {
                let draw =
                    passes.prepare(level, &frame, Some(&targets), (&cache, [&area, &search]), &device, &mut binds);
                let draw = draw.expect("the passes of a compiled preset");
                let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
                draw.draw(&mut encoder, &frame_aa);
                queue.submit([encoder.finish()]);
            });
            assert_eq!(drawn, None, "{level}");
            assert!(passes.prepare(level, &frame, None, (&cache, [&area, &search]), &device, &mut binds).is_none());
        }
        assert_eq!(cache.pipelines().count(), 12);
    }
}
