use bevy::prelude::App;
use bevy::shader::Shader;

pub fn embed(app: &mut App) {
    crate::particles::render::embed_shaders(app);
    crate::particles::shadow_query::embed_shaders(app);
    crate::render::geotags::embed_shaders(app);
    crate::render::hooks::embed_shaders(app);
    crate::render::lighting::game::embed_shaders(app);
    crate::render::lighting::local::embed_shaders(app);
    crate::render::objects::foreground::embed_shaders(app);
    crate::render::objects::material::embed_shaders(app);
    crate::render::post::embed_shaders(app);
    crate::render::post::fsr::embed_shaders(app);
    crate::render::ribbons::embed_shaders(app);
    crate::render::sky::embed_shaders(app);
    crate::render::terrain::material::embed_shaders(app);
    crate::ride::helicopter::embed_shaders(app);
    crate::ride::snowballs::embed_shaders(app);
    crate::rider::ghosts::embed_shaders(app);
    crate::rider::material::embed_shaders(app);
}

pub fn added() -> Vec<Shader> {
    let mut out: Vec<Shader> = Vec::new();
    let all = [
        crate::model_view::gpu::added_shaders().to_vec(),
        crate::ui::gpu::added_shaders().to_vec(),
        crate::ui::gpu::mouse_cursor::added_shaders().to_vec(),
        crate::ui::fade::added_shaders().to_vec(),
        crate::ui::globe::render::added_shaders().to_vec(),
    ];
    for shader in all.into_iter().flatten() {
        if !out.iter().any(|s| s.path == shader.path) {
            out.push(shader);
        }
    }
    out
}
