use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use anyhow::Result;
use bevy::math::Affine2;
use bevy::prelude::*;
use bevy::render::render_resource::Face;
use ssx_assets::content::GameContent;
use ssx_assets::content::track_packages::{TextureChoice, TrackPackages, Usage};
use ssx_assets::texture_slots;
use ssx_assets::track_objects::TrackObjects;
use ssx_content::ContentId;
use ssx_content::material::{MaterialDef, TextureRef};
use ssx_content::texture::Want;

use super::load::parallel_map;
use super::{ALPHA_CUTOFF, EffectKind};
use crate::render::fx_states::{self, SamplerStates};
use crate::render::lighting::game::GameLightAssets;
use crate::render::objects::foreground::{ForegroundExtension, ForegroundMaterial, ForegroundParams};
use crate::render::objects::material::{
    ObjectExtension, ObjectMaterial, ObjectParams, ObjectShading, PLACEMENT_BUFFER,
};
use crate::render::reload::BuiltImages;
use crate::render::shadows::ShadowPassKey;
use crate::render::terrain::textures::{MipChain, Origin, Texels, source_chain, source_recipe, texture_2d};
use crate::rider::material::{
    CharacterExtension, CharacterLightUniform, CharacterMaterial, CharacterParams, CharacterShading,
};

#[derive(Clone, Debug)]
pub(super) struct MaterialSpec {
    kind: EffectKind,
    cull: Option<Face>,
    pub(super) shadow_pass: ShadowPassKey,
    pub(super) shadow_alpha: Vec4,
    base_color: Option<usize>,
    pub(super) normal: Option<usize>,
    pub(super) specular: Option<usize>,
    scatter: Option<usize>,
    sparkle: Option<usize>,
    pub(super) ambient: Option<usize>,
    pub(super) character: Option<CharacterParams>,
    pub(super) params: ObjectParams,
    uv_scale: Vec2,
    foreground: Option<ForegroundSpec>,
    base_colour: Option<[f32; 4]>,
    pub(super) tangent_sign: bool,
    pub(super) hook: Option<u64>,
    pub(super) hook_key: String,
}

#[derive(Clone, Debug)]
struct ForegroundSpec {
    textures: [usize; 4],
    occlusion: Option<usize>,
    normal: Option<usize>,
    params: ForegroundParams,
}

#[derive(Clone, Debug)]
struct TexFile {
    src: TextureRef,
    origin: Origin,
    want: Want,
    sampler: SamplerStates,
}

struct MaterialFiles {
    kind: EffectKind,
    cull: Option<Face>,
    shadow_pass: ShadowPassKey,
    shadow_alpha: Vec4,
    base_color: Option<TexFile>,
    normal: Option<TexFile>,
    specular: Option<TexFile>,
    scatter: Option<TexFile>,
    sparkle: Option<TexFile>,
    ambient: Option<TexFile>,
    character: Option<CharacterParams>,
    foreground: [Option<TexFile>; 5],
    foreground_params: ForegroundParams,
    params: ObjectParams,
    uv_scale: Vec2,
    base_colour: Option<[f32; 4]>,
    hook: Option<u64>,
}

pub(super) struct MaterialInput<'a> {
    pub(super) def: &'a MaterialDef,
    pub(super) tangent_sign: bool,
}

impl MaterialFiles {
    fn new(big_root: &Path, m: &MaterialDef, problems: &mut Vec<String>) -> MaterialFiles {
        let effect = m.effect.as_str();
        let mut kind = EffectKind::of(effect);
        if (effect == texture_slots::PLAYER_APPAREL_EFFECT || effect == texture_slots::PLAYER_BOARD_EFFECT)
            && m.float("glowEnable").unwrap_or(0.0) >= ALPHA_CUTOFF
        {
            kind = EffectKind::Opaque;
        }
        let shading = ObjectShading::of(effect);
        let character_shading = CharacterShading::of(effect);
        let player = effect.starts_with("player_");
        let techniques = texture_slots::techniques(effect);
        let content = GameContent::of(big_root);
        let slots = texture_slots::object_slots(effect);
        let mut file = |param: &str| -> Option<TexFile> {
            if !slots.contains(&param) {
                return None;
            }
            let src = m.textures.get(param)?;
            let sampler = match fx_states::sampler_in(effect, techniques, &format!("{param}Sampler")) {
                Ok(s) => s,
                Err(e) => {
                    problems.push(format!("{}: {param} not sampled by {effect}: {e:#}", m.name));
                    return None;
                }
            };
            match src {
                TextureRef::Path(rel) => {
                    problems.push(format!("{}: {param} {rel:?} is not a texture id", m.name));
                    return None;
                }
                TextureRef::Id(id) if !content.has(id) => {
                    problems.push(format!("{}: {param} {id} missing", m.name));
                    return None;
                }
                TextureRef::Id(_) | TextureRef::ModelImage { .. } => {}
            }
            let want = texture_slots::slot_want(param);
            Some(TexFile { src: src.clone(), origin: Origin::Registry, want, sampler })
        };
        let tile = |name: &str| match m.vectors.get(name).map(Vec::as_slice) {
            Some(&[u, v, ..]) => Vec2::new(u, v),
            _ => Vec2::ZERO,
        };
        let mut unset = Vec::new();
        let mut float = |name: &str, default: f32| {
            m.float(name).unwrap_or_else(|| {
                unset.push(name.to_string());
                default
            })
        };
        let mut foreground: [Option<TexFile>; 5] = Default::default();
        let mut foreground_params = ForegroundParams::default();
        let mut params = ObjectParams::default();
        let mut character = None;
        let (base_color, uv_scale) = if kind == EffectKind::Foreground {
            foreground = texture_slots::FOREGROUND_TEXTURES.map(&mut file);
            let [base, red, green, ao] = ["baseChannelTile", "redChannelTile", "greenChannelTile", "aoTile"].map(tile);
            foreground_params = ForegroundParams {
                tiles: Vec4::new(base.x, red.x, green.x, float("snowBias", 0.0)),
                ao_tile: Vec4::new(ao.x, ao.y, 0.0, 0.0),
            };
            (foreground[1].clone(), Vec2::ONE)
        } else {
            let fall = match m.vectors.get("snowFallDirection").map(Vec::as_slice) {
                Some(&[x, y, z, ..]) => Vec3::new(x, y, z),
                _ => Vec3::ZERO,
            };
            let (normal_tile, specular_tile) = (tile("normalTile"), tile("specularTile"));
            params = ObjectParams {
                shading: Vec4::new(
                    shading as u8 as f32,
                    float("specularIntensity", 0.0),
                    float("specularEccentricity", 0.0),
                    if shading == ObjectShading::Foliage || player {
                        0.0
                    } else {
                        float("glowEnable", 0.0) * float("glowIntensity", 0.0)
                    },
                ),
                tiles: Vec4::new(normal_tile.x, normal_tile.y, specular_tile.x, specular_tile.y),
                snow_fall: fall.extend(0.0),
                alpha_test: Vec4::new(if kind == EffectKind::Cutout { ALPHA_CUTOFF } else { 0.0 }, 0.0, 0.0, 0.0),
                ..default()
            };
            character = character_shading.map(|c| {
                let glow = if c == CharacterShading::Apparel {
                    let colour = m.vectors.get("glowColour").map_or(Vec3::ZERO, |v| {
                        Vec3::new(
                            v.first().copied().unwrap_or(0.0),
                            v.get(1).copied().unwrap_or(0.0),
                            v.get(2).copied().unwrap_or(0.0),
                        )
                    });
                    colour * float("glowEnable", 0.0) * float("glowIntensity", 0.0)
                } else {
                    Vec3::ZERO
                };
                let mut p = CharacterParams::new(c, params.shading.y, params.shading.z, glow);
                if matches!(c, CharacterShading::Board | CharacterShading::Secondary)
                    && let Some(fx) = Some(m.effect.as_str()).filter(|e| !e.is_empty())
                    && let Ok(b) = crate::render::fx_states::param_default(fx, "hologlitchMaxBloomDiffuse")
                {
                    p.holo_bloom = Vec4::new(b[0], b[1], b[2], p.holo_bloom.w);
                }
                if c == CharacterShading::Board {
                    p.board = Vec4::new(
                        float("rimMult", 0.0),
                        float("glowEnable", 0.0) * float("glowIntensity", 0.0),
                        0.0,
                        0.0,
                    );
                }
                p
            });
            if shading == ObjectShading::Advanced {
                params.snow = Vec4::new(
                    float("snowBlendOffset", 0.0),
                    float("snowBlendPoint", 0.0),
                    float("snowBlendRange", 0.0),
                    float("snowSpecularIntensity", 0.0),
                );
                params.snow_fall.w = float("snowEccentricity", 0.0);
                params.scatter = Vec4::new(
                    float("snowScatterTile", 0.0),
                    float("snowScatterAmount", 0.0),
                    float("snowNormalBlendOffset", 0.0),
                    0.0,
                );
            }
            let has_tile = fx_states::effect(effect)
                .is_ok_and(|fx| fx.parameters.iter().any(|p| p.name.as_deref() == Some("diffuseTile")));
            (file(texture_slots::DIFFUSE_TEXTURE), if has_tile { tile("diffuseTile") } else { Vec2::ONE })
        };
        let advanced = shading == ObjectShading::Advanced && kind != EffectKind::Foreground;
        let cull = techniques.iter().find_map(|t| fx_states::cull(effect, t).ok());
        let shadow_technique =
            if character_shading.is_some() { "render_shadowbuffer_GpuSkinned4" } else { "render_bc_shadowbuffer" };
        let glow_enable = m.float("glowEnable").unwrap_or(0.0);
        let files = MaterialFiles {
            kind,
            cull: None,
            shadow_pass: ShadowPassKey::of(effect, shadow_technique),
            shadow_alpha: crate::render::shadows::shadow_alpha(effect, shadow_technique, glow_enable),
            base_color,
            normal: file(texture_slots::NORMAL_TEXTURE),
            specular: if kind == EffectKind::Foreground { None } else { file(texture_slots::SPECULAR_TEXTURE) },
            scatter: if advanced { file(texture_slots::SCATTER_NORMAL_MAP) } else { None },
            sparkle: if advanced { file(texture_slots::SPARKLE_NORMAL_MAP) } else { None },
            ambient: if character_shading.is_some() { file(texture_slots::AMB_OCCLUSION_TEXTURE) } else { None },
            character,
            foreground,
            foreground_params,
            params,
            uv_scale,
            base_colour: m.base_colour,
            hook: request_hook(m, character_shading.is_some(), problems),
        };
        let cull = cull.unwrap_or_else(|| {
            problems.push(format!("{}: no render states for {effect:?}; back faces culled", m.name));
            Some(Face::Back)
        });
        let cull = if m.double_sided == Some(true) { None } else { cull };
        let files = MaterialFiles { cull, ..files };
        if !unset.is_empty() {
            problems.push(format!("{}: unset, effect defaults (0) used: {}", m.name, unset.join(" ")));
        }
        files
    }
}

fn slots(f: &mut MaterialFiles) -> impl Iterator<Item = &mut Option<TexFile>> {
    [&mut f.base_color, &mut f.normal, &mut f.specular, &mut f.scatter, &mut f.sparkle, &mut f.ambient]
        .into_iter()
        .chain(f.foreground.iter_mut())
}

fn decide_textures(
    big_root: &Path,
    (packages, vault, beside): (&TrackPackages, &TrackObjects, Usage),
    files: &mut [MaterialFiles],
    problems: &mut Vec<String>,
) -> Usage {
    let ids: BTreeSet<ContentId> = files
        .iter_mut()
        .flat_map(slots)
        .filter_map(|t| match t.as_ref().map(|t| &t.src) {
            Some(TextureRef::Id(id)) => Some(id.clone()),
            _ => None,
        })
        .collect();
    let content = GameContent::of(big_root);
    let pass = packages.textures(&content, vault, &ids, beside);
    if pass.outcomes.is_empty() {
        return pass.used;
    }
    let refused = pass.outcomes.iter().filter(|o| o.refused.is_some()).count();
    problems.push(format!(
        "package textures: {} taken, {refused} not ({} bytes decoded with the models' images, of {})",
        pass.outcomes.len() - refused,
        pass.used.image_bytes,
        ssx_assets::content::track_packages::MAX_IMAGE_BYTES
    ));
    for f in files.iter_mut() {
        for slot in slots(f) {
            let Some(TextureRef::Id(id)) = slot.as_ref().map(|t| t.src.clone()) else { continue };
            match pass.choices.get(&id) {
                Some(TextureChoice::Package { source, layer, canonical }) => {
                    if let Some(t) = slot.as_mut() {
                        t.src = TextureRef::Id(canonical.clone());
                        t.origin = Origin::Package(source.clone(), *layer);
                    }
                }
                Some(TextureChoice::Disc) => {
                    if let Some(t) = slot.as_mut() {
                        t.origin = Origin::Base;
                    }
                }
                Some(TextureChoice::Unavailable(why)) => {
                    problems.push(format!("{id}: not drawn: {why}"));
                    *slot = None;
                }
                None => {}
            }
        }
    }
    pass.used
}

pub(super) fn prepare_materials(
    big_root: &Path,
    materials: &[MaterialInput<'_>],
    track: Option<(&TrackPackages, &TrackObjects, Usage)>,
    problems: &mut Vec<String>,
) -> Result<(BuiltImages, Vec<MaterialSpec>, Option<Usage>)> {
    let mut files: Vec<MaterialFiles> =
        materials.iter().map(|m| MaterialFiles::new(big_root, m.def, problems)).collect();
    let drawn = track.map(|track| decide_textures(big_root, track, &mut files, problems));
    let mut items: Vec<(TextureRef, Origin, Want)> = files
        .iter()
        .flat_map(|f| {
            [&f.base_color, &f.normal, &f.specular, &f.scatter, &f.sparkle, &f.ambient].into_iter().chain(&f.foreground)
        })
        .flatten()
        .map(|t| (t.src.clone(), t.origin.clone(), t.want))
        .collect();
    items.sort();
    items.dedup();
    let decoded = parallel_map(&items, |(src, origin, want)| source_chain(big_root, src, origin, want));
    let mut chains: HashMap<(TextureRef, Origin, Want), MipChain> = HashMap::new();
    for (item, result) in items.into_iter().zip(decoded) {
        match result {
            Ok(chain) => {
                chains.insert(item, chain);
            }
            Err(e) => problems.push(format!("{e:#}")),
        }
    }

    let mut images = Vec::new();
    let mut image_ids: HashMap<(TextureRef, Origin, Texels, [u32; 8]), usize> = HashMap::new();
    let mut sampler_problems = Vec::new();
    let mut image = |tex: Option<&TexFile>, texels: Texels| -> Option<usize> {
        let tex = tex?;
        let chain = chains.get(&(tex.src.clone(), tex.origin.clone(), tex.want))?;
        let sampler = match tex.sampler.surface_sampler() {
            Ok(s) => s,
            Err(e) => {
                sampler_problems.push(format!("{}: {e:#}", texture_name(&tex.src)));
                return None;
            }
        };
        let recipe = source_recipe(big_root, &tex.src, &tex.origin, tex.want, texels, sampler.clone())?;
        let key = (tex.src.clone(), tex.origin.clone(), texels, tex.sampler.key());
        Some(*image_ids.entry(key).or_insert_with(|| {
            images.push((texture_2d(chain, texels, sampler), recipe));
            images.len() - 1
        }))
    };
    let mut specs = Vec::with_capacity(files.len());
    for (f, input) in files.iter().zip(materials) {
        let [mask, base, red, green, occlusion] = &f.foreground;
        let channels = [mask, base, red, green].map(|p| image(p.as_ref(), Texels::Linear));
        let normal = image(f.normal.as_ref(), Texels::NormalXy);
        let foreground = match channels {
            [Some(mask), Some(base), Some(red), Some(green)] => Some(ForegroundSpec {
                textures: [mask, base, red, green],
                occlusion: image(occlusion.as_ref(), Texels::Linear),
                normal,
                params: ForegroundParams {
                    ao_tile: f.foreground_params.ao_tile.with_z(f32::from(u8::from(normal.is_some()))),
                    ..f.foreground_params
                },
            }),
            _ => None,
        };
        let mut params = f.params;
        params.scatter.w = f32::from(u8::from(normal.is_some()));
        let bias = |t: &Option<TexFile>| t.as_ref().map_or(0.0, |t| t.sampler.lod_bias);
        params.lod_bias = Vec4::new(bias(&f.base_color), bias(&f.normal), bias(&f.specular), bias(&f.scatter));
        let character_bias = Vec4::new(bias(&f.base_color), bias(&f.normal), bias(&f.specular), bias(&f.ambient));
        specs.push(MaterialSpec {
            kind: f.kind,
            cull: f.cull,
            shadow_pass: f.shadow_pass,
            shadow_alpha: f.shadow_alpha,
            base_color: image(f.base_color.as_ref(), Texels::Linear),
            normal,
            specular: image(f.specular.as_ref(), Texels::Linear),
            scatter: image(f.scatter.as_ref(), Texels::Linear),
            sparkle: image(f.sparkle.as_ref(), Texels::Linear),
            ambient: image(f.ambient.as_ref(), Texels::Linear),
            character: f.character.map(|c| CharacterParams {
                shading: c.shading.with_w(f32::from(u8::from(normal.is_some()))),
                lod_bias: character_bias,
                ..c
            }),
            params,
            uv_scale: if foreground.is_some() { Vec2::ONE } else { f.uv_scale },
            foreground,
            base_colour: f.base_colour,
            tangent_sign: input.tangent_sign,
            hook: f.hook,
            hook_key: input.def.name.clone(),
        });
    }
    problems.extend(sampler_problems);
    Ok((images, specs, drawn))
}

impl MaterialSpec {
    pub(super) fn keyed(big_root: &Path, def: &MaterialDef, tangent_sign: bool, problems: &mut Vec<String>) -> Self {
        let f = MaterialFiles::new(big_root, def, problems);
        let [mask, base, red, green, _] = &f.foreground;
        let foreground = [mask, base, red, green].iter().all(|t| t.is_some()).then_some(ForegroundSpec {
            textures: [0; 4],
            occlusion: None,
            normal: None,
            params: f.foreground_params,
        });
        MaterialSpec {
            kind: f.kind,
            cull: f.cull,
            shadow_pass: f.shadow_pass,
            shadow_alpha: f.shadow_alpha,
            base_color: None,
            normal: None,
            specular: None,
            scatter: None,
            sparkle: None,
            ambient: None,
            character: f.character,
            params: f.params,
            uv_scale: if foreground.is_some() { Vec2::ONE } else { f.uv_scale },
            foreground,
            base_colour: f.base_colour,
            tangent_sign,
            hook: f.hook,
            hook_key: def.name.clone(),
        }
    }

    pub(super) fn character_material(&self, images: &[Handle<Image>], light: &GameLightAssets) -> CharacterMaterial {
        let image_or =
            |i: Option<usize>, fallback: &Handle<Image>| i.map_or_else(|| fallback.clone(), |i| images[i].clone());
        let drawn = self.hook.and_then(|h| crate::render::hooks::runtime::drawn(h, &self.hook_key));
        let params = self.character.unwrap_or_else(|| {
            let p = self.params.shading;
            CharacterParams::new(CharacterShading::Body, p.y, p.z, Vec3::ZERO)
        });
        CharacterMaterial {
            base: self.standard_material(images),
            extension: CharacterExtension {
                light: light.uniform,
                rider: CharacterLightUniform::default(),
                params,
                normal: image_or(self.normal, &light.flat_normal),
                specular: image_or(self.specular, &light.white),
                ambient: image_or(self.ambient, &light.white),
                level_light: crate::render::lighting::game::LEVEL_LIGHT,
                shadow_alpha: self.shadow_alpha,
                local_lights: crate::render::lighting::local::LOCAL_LIGHT_BUFFER,
                local_light_textures: crate::render::lighting::local::LOCAL_LIGHT_TEXTURES,
                frame: crate::rider::material::RIDER_FRAME,
                shadow_pass: self.shadow_pass,
                look: crate::rider::material::CharacterLook::default(),
                part_mask: crate::rider::material::NO_PART_MASK,
                hook: drawn,
                hook_wanted: self.hook.map(|h| (h, self.hook_key.clone())),
                hook_epoch: drawn.map_or(0, crate::render::hooks::runtime::epoch),
                ldr_tonemap: crate::render::objects::material::LDR_TONEMAP_BUFFER,
            },
        }
    }

    pub(super) fn standard_material(&self, images: &[Handle<Image>]) -> StandardMaterial {
        let cutout = self.kind == EffectKind::Cutout;
        StandardMaterial {
            base_color: match self.base_colour {
                Some([r, g, b, a]) => Color::linear_rgba(r, g, b, a),
                None => Color::WHITE,
            },
            base_color_texture: self.base_color.map(|i| images[i].clone()),
            alpha_mode: if cutout { AlphaMode::Mask(ALPHA_CUTOFF) } else { AlphaMode::Opaque },
            double_sided: self.cull.is_none(),
            cull_mode: self.cull,
            uv_transform: Affine2::from_scale(self.uv_scale),
            ..default()
        }
    }

    fn object_material(&self, images: &[Handle<Image>], light: &GameLightAssets) -> ObjectMaterial {
        let drawn = self.hook.and_then(|h| crate::render::hooks::runtime::drawn(h, &self.hook_key));
        let image_or =
            |i: Option<usize>, fallback: &Handle<Image>| i.map_or_else(|| fallback.clone(), |i| images[i].clone());
        ObjectMaterial {
            base: self.standard_material(images),
            extension: ObjectExtension {
                light: light.uniform,
                params: self.params,
                normal: image_or(self.normal, &light.flat_normal),
                specular: image_or(self.specular, &light.white),
                scatter: image_or(self.scatter, &light.neutral_rgb),
                sparkle: image_or(self.sparkle, &light.neutral_rgb),
                shadow_alpha: self.shadow_alpha,
                placements: PLACEMENT_BUFFER,
                local_lights: crate::render::lighting::local::LOCAL_LIGHT_BUFFER,
                local_light_textures: crate::render::lighting::local::LOCAL_LIGHT_TEXTURES,
                ldr_tonemap: crate::render::objects::material::LDR_TONEMAP_BUFFER,
                shadow_pass: self.shadow_pass,
                ldr: false,
                tangent_sign: self.tangent_sign,
                hook: drawn,
                hook_wanted: self.hook.map(|h| (h, self.hook_key.clone())),
                hook_epoch: drawn.map_or(0, crate::render::hooks::runtime::epoch),
            },
        }
    }

    pub(super) fn add_low(
        &self,
        images: &[Handle<Image>],
        light: &GameLightAssets,
        objects: &mut Assets<ObjectMaterial>,
        blend: bool,
        ldr: bool,
    ) -> Option<Handle<ObjectMaterial>> {
        self.low_material(images, light, blend, ldr).map(|m| objects.add(m))
    }

    pub(super) fn low_material(
        &self,
        images: &[Handle<Image>],
        light: &GameLightAssets,
        blend: bool,
        ldr: bool,
    ) -> Option<ObjectMaterial> {
        if self.foreground.is_some() {
            return None;
        }
        let mut material = self.object_material(images, light);
        material.extension.params.alpha_test.y = 1.0;
        if blend {
            material.base.alpha_mode = AlphaMode::Blend;
            material.extension.ldr = ldr;
        }
        Some(material)
    }

    pub(super) fn add(
        &self,
        images: &[Handle<Image>],
        light: &GameLightAssets,
        objects: &mut Assets<ObjectMaterial>,
        foreground: &mut Assets<ForegroundMaterial>,
    ) -> MaterialHandle {
        match self.material(images, light) {
            BuiltMaterial::Object(m) => MaterialHandle::Object(objects.add(*m)),
            BuiltMaterial::Foreground(m) => MaterialHandle::Foreground(foreground.add(*m)),
        }
    }

    pub(super) fn material(&self, images: &[Handle<Image>], light: &GameLightAssets) -> BuiltMaterial {
        let image_or =
            |i: Option<usize>, fallback: &Handle<Image>| i.map_or_else(|| fallback.clone(), |i| images[i].clone());
        let Some(fg) = &self.foreground else {
            return BuiltMaterial::Object(Box::new(self.object_material(images, light)));
        };
        let [mask, base, red, green] = fg.textures.map(|i| images[i].clone());
        let material = ForegroundMaterial {
            base: StandardMaterial { base_color_texture: None, ..self.standard_material(images) },
            extension: ForegroundExtension {
                params: fg.params,
                mask,
                base,
                red,
                green,
                light: crate::render::lighting::game::LEVEL_LIGHT,
                occlusion: image_or(fg.occlusion, &light.white),
                normal: image_or(fg.normal, &light.flat_normal),
                shadow_pass: self.shadow_pass,
            },
        };
        BuiltMaterial::Foreground(Box::new(material))
    }
}

pub(super) enum BuiltMaterial {
    Object(Box<ObjectMaterial>),
    Foreground(Box<ForegroundMaterial>),
}

#[derive(Clone)]
pub enum MaterialHandle {
    Object(Handle<ObjectMaterial>),
    Foreground(Handle<ForegroundMaterial>),
}

fn request_hook(m: &MaterialDef, character: bool, problems: &mut Vec<String>) -> Option<u64> {
    use crate::render::hooks::runtime::{HookRequest, refusal, request};
    use ssx_content::material::Family;
    let hook = m.shader.as_ref()?;
    let (family, drawn_by) =
        if character { (Family::Character, "the riders") } else { (Family::Object, "the objects") };
    let why = if m.family != Some(family) {
        format!("{drawn_by} draw the {family:?} family's hooks, not the {:?} family's", m.family)
    } else if let Some(p) = &hook.problem {
        p.clone()
    } else if let Some(text) = hook.source.clone() {
        let r =
            if character { HookRequest::character(&hook.file, text) } else { HookRequest::object(&hook.file, text) };
        let hash = request(r);
        match refusal(hash) {
            None => return Some(hash),
            Some(why) => format!("refused: {why}"),
        }
    } else {
        format!("{}: its text was not read", hook.file)
    };
    problems.push(format!("{}: its shader hook is not used ({why}); the family's own shader draws", m.name));
    None
}

fn texture_name(src: &TextureRef) -> String {
    match src {
        TextureRef::Id(id) => id.to_string(),
        TextureRef::ModelImage { model, image, .. } => format!("{model} image {image}"),
        TextureRef::Path(p) => format!("{p:?}"),
    }
}
