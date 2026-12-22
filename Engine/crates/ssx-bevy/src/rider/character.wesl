import bevy_pbr::render::{
    pbr_fragment::pbr_input_from_standard_material,
    forward_io::{VertexOutput, FragmentOutput},
    pbr_functions::main_pass_post_lighting_processing,
    mesh_types::MESH_FLAGS_SHADOW_RECEIVER_BIT,
    mesh_view_bindings::view,
};
import package::render::lighting::game_lighting as gl;
import package::rider::character_normal::{
    params, rider, normal_map, character_sampler, rider_dynamic, rider_shadow_point,
    HAIR, EYE, APPAREL, BOARD, SECONDARY, ps5_alpha, ps5_normal, holo, holo_on, holo_nz, holo_kill,
};
@if(SSX_HOOK_SURFACE)
import super::hook;
@if(SSX_HOOK_SURFACE)
import package::rider::hook_types::{SurfaceIn, Surface};
@if(SSX_HOOK_SURFACE)
import bevy_pbr::render::{mesh_view_bindings::globals, pbr_bindings};
@if(SSX_HOOK_SURFACE)
import package::rider::character_normal::{look, part_mask, base_surface, look_slot};
@if(SSX_HOOK_SURFACE)
import package::render::hooks::guard;

@if(SSX_LOCAL_LIGHTS)
var<private> light: gl::GameLight;
@else
@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> light: gl::GameLight;
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var specular_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(106) var ambient_map: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(107) var<storage, read> level: gl::LevelLight;
// (the Custom Event Menus mod: the screen's tone map (its curve, the lighting's multiplier and the exposure it's adapted
// to), for a board's glow: the post chain's LDR tone-map buffer)
struct GlowTonemap {
    hable_a: vec4<f32>,
    hable_b: vec4<f32>,
    exposure: vec4<f32>,
}
@group(constants::MATERIAL_BIND_GROUP) @binding(122) var<storage, read> glow_tonemap: GlowTonemap;

// The scene's value that the screen's tone map takes to `want` (each channel, as the tone map writes it before its
// square root): its curve run backwards (its fraction solved as a quadratic), before the exposure.
// (a custom suit's metal part's shine: its colour times this (a full-bright colour, after its shading, about this
// much under white))
const METAL_GAIN: f32 = 1.6;

fn tonemap_inverse(want: vec3<f32>, h: GlowTonemap) -> vec3<f32> {
    let y = min(want, vec3(0.985)) / h.hable_b.z + h.hable_b.y;
    let p = min(h.hable_a.x * (y - 1.0), vec3(-1e-6));
    let q = h.hable_a.y * y - h.hable_a.z;
    let r = h.hable_b.x * y - h.hable_a.w;
    let d = max(q * q - 4.0 * p * r, vec3(0.0));
    return max((-q - sqrt(d)) / (2.0 * p), vec3(0.0));
}

fn pow_safe(x: f32, y: f32) -> f32 {
    return exp2(y * log2(max(x, 1e-7)));
}

fn player_shadow_test(frag_coord: vec2<f32>) -> f32 {
    let point = rider_shadow_point();
    if point.w <= 0.0 {
        return 1.0;
    }
    return round(saturate(gl::shadow_query(point.xyz)) * 255.0) / 255.0;
}

@if(SSX_HOOK_SURFACE)
fn hook_glow(s: Surface, mask: f32, albedo: vec3<f32>) -> vec3<f32> {
    let g = s.glow.rgb * mask * s.glow_mult;
    return select(g, g * albedo, s.glow.a > 0.5);
}

@if(SSX_HOOK_SURFACE)
fn kept_surface(game: Surface, hook: Surface, glm: f32) -> Surface {
    return Surface(
        guard::texel4(game.base_color, hook.base_color),
        guard::texel2(game.normal_xy, hook.normal_xy),
        guard::texel3(game.specular, hook.specular),
        guard::kept(game.specular_intensity, hook.specular_intensity, 0.0, guard::SPECULAR_INTENSITY_MAX),
        guard::eccentricity(game.eccentricity, hook.eccentricity),
        guard::kept(game.rim, hook.rim, 0.0, guard::RIM_MAX),
        vec4(guard::kept3(game.glow.rgb, hook.glow.rgb, 0.0, guard::GLOW_MAX), guard::texel(game.glow.a, hook.glow.a)),
        guard::texel(game.glow_mult, hook.glow_mult),
        guard::emission(game.emission, hook.emission, glm),
    );
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
@if(SSX_LOCAL_LIGHTS)
    light = gl::frame_light();
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let effect = u32(round(params.shading.x));
    let p = in.world_position.xyz;

    var tex_n = vec2(0.5);
    var s = vec3(1.0);
    // (a custom suit's finish's gloss (its specular map's alpha: 0.5 as it is), `finish_map`)
    var s_gloss = 0.5;
    var ao_map = 1.0;
    var glow_mask = pbr_input.material.base_color.a;
@if(VERTEX_UVS_A) {
    tex_n = textureSampleBias(normal_map, character_sampler, in.uv, params.lod_bias.y).xy;
    let s4 = textureSampleBias(specular_map, character_sampler, in.uv, params.lod_bias.z);
    s = s4.rgb;
    s_gloss = s4.a;
    let ao_uv0 = textureSampleBias(ambient_map, character_sampler, in.uv, params.lod_bias.w).y;
    if effect == EYE {
        ao_map = ao_uv0;
    }
    pbr_input.material.base_color = gl::diffuse_texel(in.uv, params.lod_bias.x);
    glow_mask = pbr_input.material.base_color.a;
}
    // (the Custom Event Menus mod: a board's sides' share (its second UVs' first), for a glow round them)
    var board_sides = 0.0;
@if(VERTEX_UVS_B) {
    let ao_uv1 = textureSampleBias(ambient_map, character_sampler, in.uv_b, params.lod_bias.w).y;
    if effect == HAIR {
        ao_map = ao_uv1;
    }
    if effect == BOARD {
        board_sides = in.uv_b.x;
    }
}

@if(SSX_HOOK_SURFACE)
    var hook_uv = vec2(0.0);
@if(SSX_HOOK_SURFACE)
    var hook_uv_b = vec2(0.0);
@if(SSX_HOOK_SURFACE && VERTEX_UVS_A)
    hook_uv = in.uv;
@if(SSX_HOOK_SURFACE && VERTEX_UVS_B)
    hook_uv_b = in.uv_b;
@if(SSX_HOOK_SURFACE)
    let base = base_surface(effect, pbr_input.material.base_color, tex_n, s);
@if(SSX_HOOK_SURFACE)
    let hooked = kept_surface(base, hook::surface(
        SurfaceIn(
            hook_uv, hook_uv_b, p, normalize(in.world_normal), gl::to_eye(p), globals.time, look_slot(), effect,
        ),
        base,
        look,
        pbr_bindings::base_color_texture,
        pbr_bindings::base_color_sampler,
        normal_map,
        specular_map,
        part_mask,
        character_sampler,
    ), light.misc.y);
@if(SSX_HOOK_SURFACE) {
    pbr_input.material.base_color = hooked.base_color;
    tex_n = hooked.normal_xy;
    s = hooked.specular;
    glow_mask = hooked.base_color.a;
}

    pbr_input.material.base_color =
        ps5_alpha(effect, pbr_input.material.base_color, pbr_input.material.flags, pbr_input.material.alpha_cutoff);
    let d = pbr_input.material.base_color;

    var tangent = vec4(0.0);
    var mapped = false;
@if(VERTEX_TANGENTS && VERTEX_UVS_A) {
    tangent = in.world_tangent;
    mapped = params.shading.w > 0.0;
}
    let n = ps5_normal(in.world_normal, tangent, mapped, tex_n);

    var holo_add = vec3(0.0);
    var holo_glow = 0.0;
    if holo_on(effect) {
        let nz = holo_nz(n);
        holo_kill(nz);
        let ndc_x = (in.position.x - view.viewport.x) / view.viewport.z * 2.0 - 1.0;
        let scan = 2.0 * abs(fract(60.0 * ndc_x) - 0.5);
        let h = holo();
        if h.y > 0.0 && 1.4 * h.y > 0.3 + nz {
            holo_add = params.holo_bloom.rgb * scan;
        }
        holo_glow = (h.x + h.y) * scan * scan * scan;
    }

    let v = gl::to_eye(p);
    let receiver = (pbr_input.flags & MESH_FLAGS_SHADOW_RECEIVER_BIT) != 0u;
    let wp = vec4(p, 1.0);
    let shadow = gl::sun_shadow(wp, normalize(in.world_normal), gl::view_z(wp), in.position.xy, receiver);
@if(SSX_HOOK_SURFACE)
    let lit = gl::key_light(light, n, v, hooked.eccentricity, shadow, gl::contact_shadow(p), 1.0);
@else
    let lit = gl::key_light(light, n, v, params.shading.z, shadow, gl::contact_shadow(p), 1.0);

    var pst = 1.0;
    if effect != SECONDARY {
        pst = player_shadow_test(in.position.xy);
    }
    let preset = level.rim_fill;
    let rim_dir = normalize((view.world_from_view * vec4(preset.rim_dir.xyz, 0.0)).xyz);
    let rim_base = preset.rim_color.w * pow_safe(saturate((1.0 - abs(dot(n, v))) * (1.0 + preset.rim.y)), preset.rim.x);
    let rim_offset = 1.0 + preset.rim.w * (pow_safe(dot(n, rim_dir) * 0.5 + 0.5, preset.rim.z) - 1.0);
@if(SSX_HOOK_SURFACE)
    let rim = rim_base * rim_offset * (1.0 + preset.rim_dir.w * (pst - 1.0)) * hooked.rim;
@else
    let rim = rim_base * rim_offset * (1.0 + preset.rim_dir.w * (pst - 1.0));
    let fill = preset.fill_color.w * saturate(dot(n, preset.fill_dir.xyz)) * (1.0 + preset.fill_dir.w * (pst - 1.0));

    let dyn_ao = rider_dynamic().x;
    let albedo = d.rgb * d.rgb + holo_add;
    let spec_light = light.specular.rgb * lit.a;
@if(SSX_HOOK_SURFACE)
    let si = hooked.specular_intensity;
@else
    let si = params.shading.y;
    var col: vec3<f32>;
    if effect == HAIR {
        let tint = mix(light.ramp_shade.rgb, vec3(1.0), ao_map * ao_map);
        let spec = (si * s) * (si * s);
        col = albedo * tint * (lit.rgb + rim * preset.rim_color.rgb + fill * preset.fill_color.rgb) + spec * spec_light;
@if(SSX_HOOK_SURFACE)
        col += hook_glow(hooked, glow_mask, albedo) / max(light.misc.y, 1e-6);
    } else if effect == EYE {
        let tint = mix(light.ramp_shade.rgb, vec3(1.0), ao_map * ao_map * dyn_ao);
        let spec = (si * s.g) * (si * s.g);
        col = albedo * tint * (lit.rgb + fill * preset.fill_color.rgb) + spec * spec_light * dyn_ao;
@if(SSX_HOOK_SURFACE)
        col += hook_glow(hooked, glow_mask, albedo) / max(light.misc.y, 1e-6);
    } else {
        let tint = mix(light.ramp_shade.rgb, vec3(1.0), dyn_ao);
        let spec = (si * s.g) * (si * s.g);
        var rim_light = rim;
@if(!SSX_HOOK_SURFACE)
        if effect == BOARD {
            rim_light = rim * params.board.x;
        }
        // (the Custom Event Menus mod: a custom suit's finish: its specular map's blue its parts' metal (its green
        // already their gloss), when the map's its (`params.glow.w`): a metal's light its own colour, its shading
        // darker, its highlights stronger)
        // (its flags (`params.glow.w`): 1 its finish's map, 2 its glow in a colour picked, 4 in a run)
        let suit_flags = u32(round(max(params.glow.w, 0.0)));
        // (8: its glow only where its picture's quite solid: its parts set to glow (the rest a little under solid))
        if (suit_flags & 8u) != 0u {
            glow_mask = smoothstep(0.985, 0.997, glow_mask);
        }
        var metal = 0.0;
        var glossy = 0.0;
        var matte = 0.0;
        if (suit_flags & 1u) != 0u {
            metal = s.b;
            glossy = saturate(s_gloss * 2.0 - 1.0);
            matte = saturate(1.0 - s_gloss * 2.0);
        }
        let peak = max(albedo.r, max(albedo.g, albedo.b));
        // (a metal's light its colour as bright as the colour is (its brightness slider darkening its shine as steadily
        // as its colour), lifted so a full-bright colour shines as strongly as a plain metal; a gloss's coat reflecting
        // its surroundings less on a dark colour)
        let metal_tint = mix(vec3(1.0), albedo * METAL_GAIN, metal);
        let coat_env = mix(0.35, 1.0, saturate(peak * METAL_GAIN));
        col = albedo * (1.0 - 0.7 * metal) * tint * (lit.rgb + rim_light * preset.rim_color.rgb + fill * preset.fill_color.rgb)
            + spec * spec_light * dyn_ao * metal_tint * (1.0 + 3.0 * metal)
            + rim_light * preset.rim_color.rgb * metal_tint * metal * 0.6;
        if (suit_flags & 1u) != 0u {
            // (its surroundings as a glossy or metal part sees them: the lit sky above, the shade below, more of them
            // at grazing angles)
            let refl = reflect(-v, n);
            let fres = pow(1.0 - saturate(dot(n, v)), 5.0);
            let env = mix(light.ramp_shade.rgb, light.ramp_lit.rgb, smoothstep(-0.4, 0.6, refl.y)) * dyn_ao;
            // (glossy: a clear coat's sharp highlight (the sun's own small spot on it) and its surroundings on it)
            let sun = pow(saturate(dot(v, reflect(-light.light_dir.xyz, n))), mix(60.0, 600.0, glossy));
            let coat = sun * light.light_dir.w * shadow * light.specular.rgb * 2.5
                + env * (0.04 + 0.5 * fres) * 0.6 * coat_env;
            // (metal: its surroundings on it in its own colour, a chrome's sky and ground, a little blurred by its
            // gloss)
            let chrome = env * metal_tint * (0.25 + 0.55 * fres + 0.35 * glossy);
            col = col + coat * glossy * (1.0 - 0.5 * metal) + chrome * metal;
            // (matte: no shine at all, only a soft sheen of light at its edges, like cloth or rubber)
            col = col + albedo * rim_light * preset.rim_color.rgb * matte * 0.35 - spec * spec_light * matte * 0.5;
            col = max(col, vec3(0.0));
        }
@if(SSX_HOOK_SURFACE)
        col += hook_glow(hooked, glow_mask, albedo) / max(light.misc.y, 1e-6);
@if(!SSX_HOOK_SURFACE)
        if effect == APPAREL {
            // A port change: the glow reads as light from the cloth, not a coat of neon paint: it follows the cloth's
            // own pattern (brighter where its picture's lighter) and softens at grazing angles; a little less of it,
            // the bloom carrying the rest. (Its colour kept as the suit has it: no whitening, the glow's values are
            // strong enough that any mixing in of white washes every colour out.)
            let e = params.glow.rgb * glow_mask * rider_dynamic().y / max(light.misc.y, 1e-6);
            let lum = dot(d.rgb, vec3(0.299, 0.587, 0.114));
            let pattern = 0.35 + 1.3 * lum;
            let facing = 0.55 + 0.45 * abs(dot(n, v));
            // (the Custom Event Menus mod: a glow in a colour picked from the wheel drawn as a board's sides' glow is:
            // on the screen in its colour as picked (the tone map's pull of each channel towards white undone in a
            // run; in the menus' 3-D view each channel no further than its share of the brightest), still following
            // the cloth's pattern)
            let peak = max(params.glow.r, max(params.glow.g, params.glow.b));
            let tm = glow_tonemap;
            let k = tm.exposure.x * tm.exposure.y;
            let run = (suit_flags & 4u) != 0u;
            if (suit_flags & 2u) != 0u && peak > 0.0 && (!run || (k > 0.0 && tm.hable_b.z > 0.0)) {
                let hue = params.glow.rgb / peak;
                let lit = clamp(pattern * facing * 0.8, 0.3, 1.0);
                let amount = clamp(glow_mask * rider_dynamic().y, 0.0, 1.0);
                if run {
                    let shown = pow(hue, vec3(1.0 / 2.2)) * min(pow(lit, 1.0 / 2.2), 0.98);
                    col = mix(col, tonemap_inverse(shown * shown, tm) / k, amount);
                } else {
                    col = mix(col, hue * lit, amount);
                }
            } else if params.holo_bloom.w > 0.5 {
                col += e * pattern * facing * 0.7;
            } else {
                // (without the Enhanced Menus mod (`holo_bloom.w` 0): the glow as upstream draws it)
                col += e;
            }
        } else if effect == BOARD {
            col += params.board.y * glow_mask * rider_dynamic().y * albedo / max(light.misc.y, 1e-6);
            // (the Custom Event Menus mod: a glow round its sides, in the colour it was bought with (packed in
            // board.z, its strength board.w), the bloom spreading it)
            if params.board.w != 0.0 {
                let packed = u32(round(params.board.z));
                let srgb = vec3(f32((packed >> 16u) & 255u), f32((packed >> 8u) & 255u), f32(packed & 255u)) / 255.0;
                // (drawn in place of the rail, not added over its own colour; on the screen in its colour as picked)
                let strength = abs(params.board.w);
                // (its colour as picked, its brightest channel at 1, and how bright the slider says (0.3 to 1))
                let lin = pow(srgb, vec3(2.2));
                let peak = max(max(lin.r, lin.g), max(lin.b, 1e-4));
                let hue = lin / peak;
                let b = 0.3 + 0.7 * (1.0 - exp(-strength / 12.0));
                // (its share cubed: across the top's and base's triangles that reach a rail, it falls away at once)
                let sides = board_sides * board_sides * board_sides;
                // (a bloom: a soft light of its colour a little way onto the top and base round the rails, a little wider
                // and brighter the stronger it is (only just onto them: the share the rail's light comes from isn't
                // even across the top's and base's triangles, so further out it would show their shapes))
                let halo = pow(board_sides, mix(2.4, 1.7, b)) * (1.0 - sides);
                let tm = glow_tonemap;
                let k = tm.exposure.x * tm.exposure.y;
                if params.board.w > 0.0 && k > 0.0 && tm.hable_b.z > 0.0 {
                    // (a run: the screen's tone map takes each channel towards white on its own (a strong red orange
                    // turning yellow), so the glow drawn as the value the tone map takes to its colour on the screen,
                    // as picked, as bright as the slider says (the screen's square-rooted output its sRGB))
                    // (as bright on the screen as in the menus' 3-D view)
                    let shown = srgb / max(max(srgb.r, srgb.g), max(srgb.b, 1e-4)) * min(pow(b, 1.0 / 2.2), 0.98);
                    let want = shown * shown;
                    col = mix(col, tonemap_inverse(want, tm) / k, sides);
                    col += tonemap_inverse(want * (0.5 * halo), tm) / k;
                } else if params.board.w > 0.0 {
                    // (no tone map known yet (its first frame): as strong as picked, its weaker parts held back)
                    let edge = pow(srgb, vec3(2.2 + 0.12 * min(strength, 10.0)));
                    col = mix(col, edge * min(strength, 60.0) * 2.0 / max(light.misc.y, 1e-6), sides);
                } else {
                    // (the menus' 3-D view: no bloom, no tone mapping (each channel stopping at white), so its colour
                    // drawn as picked, its brightest channel as bright as the slider says)
                    col = mix(col, hue * b, sides);
                    col += hue * (0.35 * b) * halo;
                }
            }
        }
        col += holo_glow * albedo;
    }
@if(SSX_HOOK_SURFACE)
    col += hooked.emission;

    // (the Custom Event Menus mod: the part the shop's highlighted swatch colours pulsed white: its mask the material's
    // emissive picture, how white its emissive colour (none: 0); a little of its shape kept)
    let flash = saturate(pbr_input.material.emissive.r);
    if flash > 0.0 {
        col = mix(col, vec3(0.7 + 0.3 * saturate(dot(n, v))), flash);
    }

    let fogged = gl::apply_fog(light, col, in.world_position.w);
    var out: FragmentOutput;
    out.color = main_pass_post_lighting_processing(pbr_input, vec4(fogged, 1.0));
    return out;
}
