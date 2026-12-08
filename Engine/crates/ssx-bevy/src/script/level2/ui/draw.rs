use std::sync::Arc;

use bevy::prelude::*;
use ssx_content::menu::Picture;
use ssx_script::host::game::Draw;
use ssx_ui::game::fe::ava::mods::colour::hsv_rgb;
use ssx_ui::game::fe::ava::mods::overlay::{Item, MenuOverlay, Rect};
use ssx_ui::image::ImageData;
use ssx_ui::render::overlay::OverlayDraw;

use super::Menus;

const WHEEL: u32 = 128;
const BAR: u32 = 128;

#[derive(Default)]
pub(super) struct Generated {
    wheel: Option<(u8, Arc<ImageData>)>,
    bar: Option<(u32, Arc<ImageData>)>,
}

pub(super) fn picture_draw(p: &Picture, r: Rect) -> Draw {
    Draw::Image { x: r[0], y: r[1], w: r[2], h: r[3], texture: p.clone(), colour: 0xFFFF_FFFF }
}

fn rgba(rgb: u32) -> [f32; 4] {
    let [_, r, g, b] = rgb.to_be_bytes();
    [r, g, b, 255].map(|c| f32::from(c) / 255.0)
}

// PORT(choice): a menu picture is drawn whole inside its slot, its aspect kept (a wide cover in a square tile has bars
// of the view's background); the console's menus have no packages' pictures.
fn fitted(d: OverlayDraw, r: Rect) -> OverlayDraw {
    match d {
        OverlayDraw::Image { image, texels, color, .. } if texels[0] > 0 && texels[1] > 0 => {
            let k = (r[2] / texels[0] as f32).min(r[3] / texels[1] as f32);
            let (w, h) = (texels[0] as f32 * k, texels[1] as f32 * k);
            OverlayDraw::Image { x: r[0] + (r[2] - w) / 2.0, y: r[1] + (r[3] - h) / 2.0, w, h, image, texels, color }
        }
        other => other,
    }
}

fn moved(d: &Draw, dx: f32, dy: f32) -> Draw {
    match d.clone() {
        Draw::Text { text, x, y, colour, size, align, shadow, clip } => {
            let clip = clip.map(|[cx, cw]| [cx + dx, cw]);
            Draw::Text { text, x: x + dx, y: y + dy, colour, size, align, shadow, clip }
        }
        Draw::Rect { x, y, w, h, colour } => Draw::Rect { x: x + dx, y: y + dy, w, h, colour },
        Draw::Image { x, y, w, h, texture, colour } => Draw::Image { x: x + dx, y: y + dy, w, h, texture, colour },
    }
}

impl Generated {
    fn wheel(&mut self, value: f32) -> Arc<ImageData> {
        let key = (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        if let Some((k, img)) = &self.wheel
            && *k == key
        {
            return img.clone();
        }
        let (v, half) = (f32::from(key) / 255.0, WHEEL as f32 / 2.0);
        let mut rgba = Vec::with_capacity((WHEEL * WHEEL * 4) as usize);
        for j in 0..WHEEL {
            for i in 0..WHEEL {
                let (x, y) = ((i as f32 + 0.5 - half) / half, (half - j as f32 - 0.5) / half);
                let r = (x * x + y * y).sqrt();
                let c = hsv_rgb(y.atan2(x).to_degrees(), r.min(1.0), v);
                let alpha = ((1.0 - r) * half + 0.5).clamp(0.0, 1.0);
                let [_, cr, cg, cb] = c.to_be_bytes();
                rgba.extend([cr, cg, cb, (alpha * 255.0).round() as u8]);
            }
        }
        let img = Arc::new(ImageData { width: WHEEL, height: WHEEL, rgba, source: "mod menus: colour wheel".into() });
        self.wheel = Some((key, img.clone()));
        img
    }

    fn bar(&mut self, rgb: u32) -> Arc<ImageData> {
        if let Some((k, img)) = &self.bar
            && *k == rgb
        {
            return img.clone();
        }
        let [_, r, g, b] = rgb.to_be_bytes();
        let mut rgba = Vec::with_capacity((BAR * 4) as usize);
        for j in 0..BAR {
            let v = 1.0 - j as f32 / (BAR - 1) as f32;
            rgba.extend([r, g, b].map(|c| (f32::from(c) * v).round() as u8));
            rgba.push(255);
        }
        let img = Arc::new(ImageData { width: 1, height: BAR, rgba, source: "mod menus: brightness bar".into() });
        self.bar = Some((rgb, img.clone()));
        img
    }
}

pub(super) struct Pictures {
    pub base: usize,
    pub list: Vec<Arc<ImageData>>,
}

impl Pictures {
    fn index(&mut self, img: &Arc<ImageData>) -> usize {
        let k = match self.list.iter().position(|x| Arc::ptr_eq(x, img)) {
            Some(k) => k,
            None => {
                self.list.push(img.clone());
                self.list.len() - 1
            }
        };
        self.base + k
    }
}

pub(super) type DrawFn<'a> = dyn FnMut(&Draw, &mut Pictures) -> Option<OverlayDraw> + 'a;

impl Menus {
    pub(super) fn drawn(&mut self, o: &MenuOverlay, pics: &mut Pictures, draw: &mut DrawFn) -> Vec<OverlayDraw> {
        let mut out = Vec::new();
        let own = |img: Arc<ImageData>, r: Rect, out: &mut Vec<OverlayDraw>, pics: &mut Pictures| {
            let image = pics.index(&img);
            let (x, y, w, h) = (r[0], r[1], r[2], r[3]);
            out.push(OverlayDraw::Image { x, y, w, h, image, texels: [img.width, img.height], color: [1.0; 4] });
        };
        for item in &o.items {
            match item {
                Item::Picture { rect, picture } => {
                    if let Some(d) = draw(&picture_draw(picture, *rect), pics) {
                        out.push(fitted(d, *rect));
                    }
                }
                Item::Fill { rect: r, rgb } => {
                    out.push(OverlayDraw::Rect { x: r[0], y: r[1], w: r[2], h: r[3], color: rgba(*rgb) });
                }
                Item::Frame { rect: r, rgb, width: t } => {
                    let (color, t) = (rgba(*rgb), t.min(r[2] / 2.0).min(r[3] / 2.0).max(0.0));
                    for [x, y, w, h] in [
                        [r[0], r[1], r[2], t],
                        [r[0], r[1] + r[3] - t, r[2], t],
                        [r[0], r[1] + t, t, r[3] - 2.0 * t],
                        [r[0] + r[2] - t, r[1] + t, t, r[3] - 2.0 * t],
                    ] {
                        out.push(OverlayDraw::Rect { x, y, w, h, color });
                    }
                }
                Item::Wheel { rect, value } => own(self.generated.wheel(*value), *rect, &mut out, pics),
                Item::Bar { rect, rgb } => own(self.generated.bar(*rgb), *rect, &mut out, pics),
                Item::Canvas { package, page, row, rect, clip, .. } => {
                    let key = (package.clone(), page.clone(), row.clone());
                    let Some(list) = self.canvases.get(&key) else { continue };
                    out.push(OverlayDraw::Clip { x: clip[0], y: clip[1], w: clip[2], h: clip[3] });
                    out.extend(list.iter().filter_map(|d| draw(&moved(d, rect[0], rect[1]), pics)));
                    out.push(OverlayDraw::Unclip);
                }
            }
        }
        out
    }
}

pub(in crate::script) fn draw(
    mut l2: ResMut<super::super::Level2>,
    ui: Res<crate::shell::game_mode::GameUiRes>,
    mut pool: ResMut<crate::script::draw::DrawPool>,
    mut out: ResMut<crate::ui::UiOverlay>,
) {
    let Some(o) = ui.0.mod_menu_overlay() else { return };
    let p = &mut *pool;
    let base = p.image_count();
    let Some(scripts) = out.images.get(base..) else {
        debug!("mods: the menus' overlay not drawn: the overlay holds {} images, the pool {base}", out.images.len());
        return;
    };
    let mut pics = Pictures { base, list: scripts.to_vec() };
    let before = pics.list.len();
    let l2 = &mut *l2;
    let views = &l2.views;
    let draws =
        l2.ui.drawn(o, &mut pics, &mut |d, pics| crate::script::draw::overlay_draw(p, views, &mut pics.list, d));
    out.draws.extend(draws);
    out.images.extend(pics.list.drain(before..));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_overlay_is_drawn_in_its_slots() {
        let mut m = Menus::default();
        let key = ("pkg".to_string(), "p".to_string(), "c".to_string());
        m.canvases.insert(key, vec![Draw::Rect { x: 1.0, y: 2.0, w: 3.0, h: 4.0, colour: 0xFFFF_0000 }]);
        let view = Picture::Live(ssx_content::live::LiveId::View { package: "pkg".into(), n: 1 });
        let o = MenuOverlay {
            items: vec![
                Item::Fill { rect: [10.0, 10.0, 20.0, 20.0], rgb: 0xFF0000 },
                Item::Frame { rect: [0.0, 0.0, 10.0, 10.0], rgb: 0xFFFFFF, width: 1.0 },
                Item::Wheel { rect: [100.0, 100.0, 200.0, 200.0], value: 0.5 },
                Item::Wheel { rect: [100.0, 100.0, 200.0, 200.0], value: 0.5 },
                Item::Bar { rect: [310.0, 100.0, 20.0, 200.0], rgb: 0x00FF00 },
                Item::Picture { rect: [0.0, 0.0, 40.0, 20.0], picture: view.clone() },
                Item::Canvas {
                    package: "pkg".into(),
                    page: "p".into(),
                    row: "c".into(),
                    rect: [100.0, 50.0, 640.0, 72.0],
                    clip: [100.0, 60.0, 640.0, 62.0],
                    focused: false,
                },
            ],
            ..MenuOverlay::default()
        };
        let live = Arc::new(ImageData { width: 2, height: 2, rgba: vec![255; 16], source: "pkg:generated/a".into() });
        let mut pics = Pictures { base: 7, list: vec![live.clone()] };
        let mut seen = Vec::new();
        let draws = m.drawn(&o, &mut pics, &mut |d, pics| {
            seen.push(d.clone());
            match d {
                Draw::Rect { x, y, w, h, .. } => {
                    Some(OverlayDraw::Rect { x: *x, y: *y, w: *w, h: *h, color: [1.0; 4] })
                }
                Draw::Image { x, y, w, h, texture: Picture::Live(_), .. } => {
                    let image = pics.index(&live);
                    Some(OverlayDraw::Image { x: *x, y: *y, w: *w, h: *h, image, texels: [2, 2], color: [1.0; 4] })
                }
                _ => None,
            }
        });
        assert_eq!(pics.list.len(), 3, "the scripts' picture, one wheel, one bar");
        assert_eq!((pics.list[1].width, pics.list[2].height), (WHEEL, BAR));
        let images: Vec<_> = draws
            .iter()
            .filter_map(|x| match x {
                OverlayDraw::Image { image, .. } => Some(*image),
                _ => None,
            })
            .collect();
        assert_eq!(images, [8, 8, 9, 7]);
        assert_eq!(draws.len(), 1 + 4 + 3 + 1 + 3);
        assert!(matches!(draws[8], OverlayDraw::Image { x, w, h, .. } if (x, w, h) == (10.0, 20.0, 20.0)), "fitted");
        let picture = Draw::Image { x: 0.0, y: 0.0, w: 40.0, h: 20.0, texture: view, colour: 0xFFFF_FFFF };
        assert_eq!(seen, [picture, Draw::Rect { x: 101.0, y: 52.0, w: 3.0, h: 4.0, colour: 0xFFFF_0000 }]);
        assert!(matches!(draws[9], OverlayDraw::Clip { y, .. } if y == 60.0));
        assert!(matches!(draws[11], OverlayDraw::Unclip));
        let w = &pics.list[1];
        let at = |i: u32, j: u32| &w.rgba[((j * WHEEL + i) * 4) as usize..((j * WHEEL + i) * 4 + 4) as usize];
        assert_eq!(at(0, 0)[3], 0);
        assert!(at(WHEEL / 2, WHEEL / 2).iter().take(3).all(|&c| (126..=129).contains(&c)));
    }
}
