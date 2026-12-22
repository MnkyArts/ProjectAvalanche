use bevy::ecs::schedule::Schedule;
use ssx_content::shader::look::{Look, Part};

use super::*;
use crate::rider::material::{CharacterExtension, CharacterLightUniform, CharacterParams};

pub(crate) fn material(shading: CharacterShading, slot: u32) -> CharacterMaterial {
    CharacterMaterial {
        base: StandardMaterial { alpha_mode: AlphaMode::Mask(0.25), ..default() },
        extension: CharacterExtension {
            light: default(),
            rider: CharacterLightUniform::default(),
            params: CharacterParams::new(shading, 0.5, 12.0, Vec3::ZERO),
            normal: Handle::default(),
            specular: Handle::default(),
            ambient: Handle::default(),
            level_light: Handle::default(),
            shadow_alpha: Vec4::new(0.25, 1.0, 0.0, 0.0),
            local_lights: Handle::default(),
            local_light_textures: Handle::default(),
            frame: Handle::default(),
            ldr_tonemap: Handle::default(),
            shadow_pass: default(),
            look: CharacterLook::none(slot),
            part_mask: NO_PART_MASK,
            hook: None,
            hook_wanted: None,
            hook_epoch: 0,
        },
    }
}

fn refused_hook() -> (String, Arc<str>) {
    ("shaders/broken.wgsl".to_string(), Arc::from("fn nothing() {}\n"))
}

#[test]
fn a_refused_hook_falls_back_to_the_familys_look_hook() {
    let (file, text) = refused_hook();
    let mut world = World::new();
    world.init_resource::<Assets<CharacterMaterial>>();
    let colour = Look { whole: Part { colour: Some(0x2040ff), ..Part::default() }, ..Look::default() };
    let finish = Look {
        whole: Part {
            finish: Some(ssx_content::shader::look::Finish { specular: 1.0, eccentricity: 8.0, rim: 1.0 }),
            ..Part::default()
        },
        ..Look::default()
    };
    let mut spawn = |look: &Look, shading: CharacterShading| {
        let mut m = material(shading, 4);
        let applied = apply(&mut m, look, Some((file.as_str(), &text)), None, 4);
        let hook = LookHook::of(&applied, "suits").expect("the package's hook");
        assert!(runtime::refusal(hook.hash).is_some(), "the checker refuses it at its request");
        let handle = world.resource_mut::<Assets<CharacterMaterial>>().add(m);
        world.spawn((hook, MeshMaterial3d(handle.clone())));
        (handle, applied)
    };
    let (coloured, a) = spawn(&colour, CharacterShading::Apparel);
    assert!(a.needs_hook);
    let (finished, b) = spawn(&finish, CharacterShading::Apparel);
    assert!(!b.needs_hook);
    let (covered, _) = spawn(&colour, CharacterShading::Apparel);
    let other = (7, look_key(7));
    world.resource_mut::<Assets<CharacterMaterial>>().get_mut(&covered).expect("added").extension.hook_wanted =
        Some(other.clone());
    let mut schedule = Schedule::default();
    schedule.add_systems(fall_back);
    schedule.run(&mut world);
    let materials = world.resource::<Assets<CharacterMaterial>>();
    let wanted = |h: &Handle<CharacterMaterial>| materials.get(h).expect("added").extension.hook_wanted.clone();
    let t = template();
    assert_eq!(wanted(&coloured), Some((t, look_key(t))), "the family's look hook draws the colour");
    assert_eq!(wanted(&finished), None, "the effect's parameters draw the finish");
    assert_eq!(wanted(&covered), Some(other), "another hook since: left");
    schedule.run(&mut world);
    assert_eq!(
        world.resource::<Assets<CharacterMaterial>>().get(&finished).expect("added").extension.hook_wanted,
        None
    );
}

#[test]
fn the_familys_look_hook_is_not_followed() {
    let mut m = material(CharacterShading::Board, 15);
    let colour = Look { whole: Part { colour: Some(0x102030), ..Part::default() }, ..Look::default() };
    let applied = apply(&mut m, &colour, None, None, 15);
    assert_eq!(applied.wanted, Some((template(), LOOK_HOOK.to_string())));
    assert_eq!(LookHook::of(&applied, "suits"), None);
}

#[test]
fn mask_texels_are_checked() {
    assert!(checked_texels("m", 2, 2, &[0; 16]).is_ok());
    assert!(checked_texels("m", 0, 2, &[]).is_err());
    assert!(checked_texels("m", 4096, 1, &[0; 4096 * 4]).is_err());
    assert!(checked_texels("m", 2, 2, &[0; 15]).is_err());
}
