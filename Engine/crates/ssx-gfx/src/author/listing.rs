use ssx_formats::gfx::place::{Filter, FilterBlur};
use ssx_formats::gfx::types::{ColorTransform, Rgba};

pub const TWIN_COLOR: [u8; 4] = [0x75, 0xfb, 0xe3, 0xff];

pub fn twin_name(text: &str) -> String {
    format!("{text}#glow")
}

pub fn twin_filter() -> Filter {
    Filter::Blur { blur_x: 8.0, blur_y: 8.0, passes: 2, unk_reserved: 0 }
}

pub fn text_filter() -> Filter {
    Filter::Glow {
        color: Rgba { r: 255, g: 255, b: 255, a: 255 },
        blur: FilterBlur {
            blur_x: 4.0,
            blur_y: 4.0,
            angle: 0.0,
            distance: 0.0,
            strength: f32::from(0xB3u8) / 256.0,
            inner: true,
            knockout: false,
            composite_source: true,
            on_top: false,
            passes: 2,
        },
    }
}

pub struct TintStep {
    pub mult: i16,
    pub text: [i16; 3],
    pub twin: [i16; 3],
}

const fn step(mult: i16, text: [i16; 3], twin: [i16; 3]) -> TintStep {
    TintStep { mult, text, twin }
}

pub const HIGHLIGHT: [TintStep; 7] = [
    step(219, [31, 36, 33], [23, 36, 27]),
    step(183, [63, 73, 66], [46, 73, 54]),
    step(146, [94, 109, 99], [69, 109, 81]),
    step(110, [126, 146, 131], [92, 146, 109]),
    step(73, [157, 182, 164], [115, 182, 136]),
    step(37, [189, 219, 197], [138, 219, 163]),
    step(0, [220, 255, 230], [161, 255, 190]),
];

pub const UNHIGHLIGHT: [TintStep; 7] = [
    step(37, [189, 219, 197], [0, 0, 0]),
    step(73, [157, 182, 164], [0, 0, 0]),
    step(110, [126, 146, 131], [0, 0, 0]),
    step(146, [94, 109, 99], [0, 0, 0]),
    step(183, [63, 73, 66], [0, 0, 0]),
    step(219, [31, 36, 33], [0, 0, 0]),
    step(256, [0, 0, 0], [0, 0, 0]),
];

pub fn transform(step: &TintStep, twin: bool, alpha: i16) -> ColorTransform {
    let [r, g, b] = if twin { step.twin } else { step.text };
    ColorTransform { mult: [step.mult, step.mult, step.mult, alpha], add: [r, g, b, 0] }
}

pub fn plain(alpha: i16) -> ColorTransform {
    ColorTransform { mult: [256, 256, 256, alpha], add: [0; 4] }
}
