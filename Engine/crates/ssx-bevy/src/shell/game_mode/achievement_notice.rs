use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{CameraOutputMode, ClearColorConfig};
use bevy::core_pipeline::tonemapping::{DebandDither, Tonemapping};
use bevy::prelude::*;
use bevy::render::render_resource::{BlendState, Extent3d, TextureDimension, TextureFormat};
use bevy::tasks::{IoTaskPool, Task, block_on, poll_once};
use bevy::text::FontSize;
use ssx_assets::title_data::TitleAchievements;
use ssx_ui::game::achievements::{REGISTERED, notice};

use super::GameUiRes;
use super::perf_overlay::fonts::OverlayFonts;

const ORDER: isize = 998;
const LAYER: usize = 10;
const SHARE_OF_HEIGHT: f32 = 0.022;
const MIN_PX: f32 = 14.0;
const TOP_SHARE: f32 = 10.0;
const PANEL_ALPHA: f32 = 0.75;

enum Table {
    Loading(Task<Result<TitleAchievements, String>>),
    Ready(Arc<TitleAchievements>),
    Missing,
}

#[derive(Resource)]
pub struct NoticeOverlay {
    data: PathBuf,
    table: Option<Table>,
    pictures: HashMap<u16, Handle<Image>>,
    shown: Option<(u16, bool)>,
    fonts: OverlayFonts,
    size: Option<(f32, f32)>,
    told: BTreeSet<u16>,
}

#[derive(Component)]
struct NoticeCamera;
#[derive(Component)]
struct NoticeRoot;
#[derive(Component)]
struct NoticePanel;
#[derive(Component)]
struct NoticeIcon;
#[derive(Component)]
struct NoticeText;

pub(super) fn register(app: &mut App, big_root: &std::path::Path) {
    let data = big_root.parent().unwrap_or(big_root).to_path_buf();
    let overlay = NoticeOverlay {
        data,
        table: None,
        pictures: HashMap::new(),
        shown: None,
        fonts: OverlayFonts::named("achievement notice"),
        size: None,
        told: BTreeSet::new(),
    };
    app.insert_resource(overlay)
        .add_systems(Startup, (spawn, load))
        .add_systems(PostUpdate, show.before(bevy::ui::UiSystems::Prepare));
}

fn load(mut overlay: ResMut<NoticeOverlay>) {
    let data = overlay.data.clone();
    let task = IoTaskPool::get().spawn(async move { TitleAchievements::load(&data).map_err(|e| format!("{e:#}")) });
    overlay.table = Some(Table::Loading(task));
}

// PORT(choice): the notice is the port's panel at the top centre, its top 10 % of the height down (the game asks the
// system for its notices at the top centre: `XNotifyPositionUI(1)` at 0x823643F4 in the start-up routine 0x823643D8,
// position 1 = top, centred horizontally; the 10 % is Xenia's placement of the guide's toast, lead), with the
// achievement's picture (the title's table, as big as the two lines) and the text 2.2 % of the height (at least
// 14 px), white on black at 75 %. The console drew the guide's toast of the system, not the game's.
fn spawn(mut commands: Commands) {
    let camera = commands
        .spawn((
            Camera2d,
            Camera {
                order: ORDER,
                clear_color: ClearColorConfig::Custom(Color::NONE),
                output_mode: CameraOutputMode::Write {
                    blend_state: Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    clear_color: ClearColorConfig::None,
                },
                is_active: false,
                ..default()
            },
            Tonemapping::None,
            DebandDither::Disabled,
            Msaa::Off,
            RenderLayers::layer(LAYER),
            NoticeCamera,
        ))
        .id();
    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                top: Val::Percent(TOP_SHARE),
                justify_content: JustifyContent::Center,
                ..default()
            },
            Visibility::Hidden,
            UiTargetCamera(camera),
            NoticeRoot,
        ))
        .id();
    let panel = commands
        .spawn((
            Node { flex_direction: FlexDirection::Row, align_items: AlignItems::Center, ..default() },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, PANEL_ALPHA)),
            NoticePanel,
            ChildOf(root),
        ))
        .id();
    commands.spawn((ImageNode::default(), Node::default(), NoticeIcon, ChildOf(panel)));
    commands.spawn((
        Text::default(),
        TextFont { font_size: FontSize::Px(MIN_PX), ..default() },
        TextColor(Color::WHITE),
        TextLayout::new(Justify::Left, LineBreak::NoWrap),
        NoticeText,
        ChildOf(panel),
    ));
}

fn poll_table(overlay: &mut NoticeOverlay) {
    let Some(Table::Loading(task)) = overlay.table.as_mut() else { return };
    let Some(read) = block_on(poll_once(task)) else { return };
    overlay.table = Some(match read {
        Ok(table) => {
            let (table_only, manager_only) = table.compare(REGISTERED.iter().map(|&(_, id)| id as u16));
            if table_only.is_empty() && manager_only.is_empty() {
                info!(
                    "achievements: the title's table ({:08X}): {} achievements, the manager's ids",
                    table.title_id,
                    table.achievements.len()
                );
            } else {
                warn!(
                    "achievements: the title's table ({:08X}) and the manager differ: only in the table \
                     {table_only:?}, only in the manager {manager_only:?} (those have no notice)",
                    table.title_id
                );
            }
            Table::Ready(Arc::new(table))
        }
        Err(why) => {
            let why = ssx_core::text::shown_max(&why, 1024).to_string();
            warn!(
                "achievements: no notices ({why}): the title's table is the data folder's copy of default.xex, which \
                 the launcher's repair adds; the unlocks are recorded all the same"
            );
            Table::Missing
        }
    });
}

type CameraAndRoot<'w, 's> =
    (Query<'w, 's, &'static mut Camera, With<NoticeCamera>>, Query<'w, 's, &'static mut Visibility, With<NoticeRoot>>);

type PanelNodes<'w, 's> = (
    Query<'w, 's, (&'static mut Node, &'static mut BackgroundColor), (With<NoticePanel>, Without<NoticeIcon>)>,
    Query<'w, 's, (&'static mut ImageNode, &'static mut Node), (With<NoticeIcon>, Without<NoticePanel>)>,
);

fn show(
    mut overlay: ResMut<NoticeOverlay>,
    mut ui: Option<ResMut<GameUiRes>>,
    (mut images, mut font_assets): (ResMut<Assets<Image>>, ResMut<Assets<Font>>),
    (mut cameras, mut roots): CameraAndRoot,
    (mut panels, mut icons): PanelNodes,
    mut texts: Query<(&mut Text, &mut TextFont, &mut TextColor), With<NoticeText>>,
) {
    let overlay = &mut *overlay;
    poll_table(overlay);
    let (Ok(mut camera), Ok(mut visibility)) = (cameras.single_mut(), roots.single_mut()) else { return };
    let (Ok((mut panel, mut background)), Ok((mut icon, mut icon_node))) = (panels.single_mut(), icons.single_mut())
    else {
        return;
    };
    let Ok((mut text, mut font, mut color)) = texts.single_mut() else { return };
    let game = ui.as_mut().map(|ui| &mut ui.bypass_change_detection().0);
    let shown = game.as_ref().and_then(|g| g.fe.as_ref()).and_then(|fe| fe.achievement_notices.shown());
    let (Some((id, alpha)), Some(game)) = (shown, game) else {
        overlay.shown = None;
        if camera.is_active {
            camera.is_active = false;
            *visibility = Visibility::Hidden;
        }
        return;
    };
    if overlay.shown.map(|(shown, _)| shown) != Some(id) {
        let drawn = set_notice(overlay, game, id, (&mut text, &mut icon), &mut images);
        overlay.shown = Some((id, drawn));
        if !drawn {
            camera.is_active = false;
            *visibility = Visibility::Hidden;
        }
    }
    if overlay.shown != Some((id, true)) {
        return;
    }
    if let Some(source) = overlay.fonts.poll(&mut font_assets) {
        font.font = source;
    }
    if let (Some(target), Some(scale)) = (camera.physical_target_size(), camera.target_scaling_factor())
        && scale > 0.0
    {
        let px = (target.y as f32 * SHARE_OF_HEIGHT).max(MIN_PX).round();
        if overlay.size != Some((px, scale)) {
            overlay.size = Some((px, scale));
            font.font_size = FontSize::Px(px / scale);
            let side = (px * 2.6).round() / scale;
            (icon_node.width, icon_node.height) = (Val::Px(side), Val::Px(side));
            let (outer, gap) = ((px * 0.5).round() / scale, (px * 0.6).round() / scale);
            panel.padding = UiRect::all(Val::Px(outer));
            panel.column_gap = Val::Px(gap);
        }
    }
    background.0 = Color::srgba(0.0, 0.0, 0.0, PANEL_ALPHA * alpha);
    color.0 = Color::srgba(1.0, 1.0, 1.0, alpha);
    icon.color = Color::srgba(1.0, 1.0, 1.0, alpha);
    if overlay.fonts.idle() && overlay.size.is_some() && !camera.is_active {
        *visibility = Visibility::Visible;
        camera.is_active = true;
    }
}

fn set_notice(
    overlay: &mut NoticeOverlay,
    game: &mut ssx_ui::game::GameUi,
    id: u16,
    (text, icon): (&mut Text, &mut ImageNode),
    images: &mut Assets<Image>,
) -> bool {
    let Some(Table::Ready(table)) = overlay.table.as_ref() else {
        if overlay.told.insert(id) {
            info!("achievements: {id:#04x}'s notice is not drawn: the title's table is not there");
        }
        return false;
    };
    let language = notice::table_language(game.loc.language);
    let (Some(entry), Some(name)) = (table.achievements.get(&id), table.name(id, language)) else {
        if overlay.told.insert(id) {
            warn!("achievements: {id:#04x}'s notice is not drawn: the title's table has no name for it");
        }
        return false;
    };
    let lines = notice::text(&mut game.loc, name, entry.gamerscore);
    text.0 = format!("{}\n{}", lines.heading, lines.line);
    overlay.fonts.need(&text.0);
    let picture = &entry.picture;
    icon.image = overlay
        .pictures
        .entry(id)
        .or_insert_with(|| {
            let size = Extent3d { width: picture.width, height: picture.height, depth_or_array_layers: 1 };
            let (dimension, format) = (TextureDimension::D2, TextureFormat::Rgba8UnormSrgb);
            images.add(Image::new(size, dimension, picture.rgba.clone(), format, RenderAssetUsages::RENDER_WORLD))
        })
        .clone();
    info!("achievements: the notice of {id:#04x} ({}G, {name})", entry.gamerscore);
    true
}
