// The mouse's cursor: a sleek arrow cut like ice (two facets) whose inside inverts what is behind it, with a thin
// glowing amber edge, a glint at its tip and a soft shadow; a shimmer runs along it over something to click, and a
// ripple spreads from its tip on a click.
struct Cursor {
    at: vec2<f32>,      // its tip (pixels of the view)
    view: vec2<f32>,    // the view's size
    size: f32,          // its height (pixels)
    hand: f32,          // over something to click (0 to 1)
    down: f32,          // the button down (0 to 1)
    time: f32,          // seconds (wrapping)
    pressed: f32,       // seconds since the last click
    click_x: f32,       // where the tip was then (pixels of the view): its ripple stays there
    click_y: f32,       // (two numbers, not a pair: a pair would be placed further on, and the block too long)
    _pad0: f32,
};
@group(0) @binding(0) var<uniform> c: Cursor;
// the menus' finished picture (gamma)
@group(0) @binding(1) var behind: texture_2d<f32>;
// (drawn over a camera after the menus', the 3-D rider's: its picture, linear, see-through where it drew nothing)
@group(0) @binding(2) var over: texture_2d<f32>;

struct Out {
    @builtin(position) position: vec4<f32>,
    // (from the tip; from where it was clicked; which: 0 the cursor, 1 the click's ripple)
    @location(0) p: vec2<f32>,
    @location(1) from_click: vec2<f32>,
    @location(2) @interpolate(flat) which: u32,
};

// how far round it's drawn (its glow), and round where it was clicked (the ripple), in heights of the arrow
const REACH: f32 = 0.5;
const RIPPLE_REACH: f32 = 0.9;
// how long the ripple lasts (seconds)
const RIPPLE: f32 = 0.45;
// its tip; its shape the same either side of its middle line (from the tip to the notch, where its two facets meet),
// tilted from straight down by this (radians) like a pointer; its wings out from the middle, and how far along they
// and the notch are (in heights)
const TIP: vec2<f32> = vec2(0.05, 0.06);
const TILT: f32 = 0.49;
const WING: f32 = 0.33;
const WING_ALONG: f32 = 0.88;
const NOTCH_ALONG: f32 = 0.64;

// a point of its shape (across its middle line, along it) on the view, in heights
fn shape(across: f32, along: f32) -> vec2<f32> {
    let cs = cos(TILT);
    let sn = sin(TILT);
    return TIP + vec2(across * cs + along * sn, -across * sn + along * cs);
}

// (instance 0: the cursor; 1: its click's ripple, where it was clicked, gone once it's faded)
@vertex
fn vs(@builtin(vertex_index) i: u32, @builtin(instance_index) which: u32) -> Out {
    let corner = vec2(f32(i & 1u), f32((i >> 1u) & 1u));
    var px = c.at + (corner * (1.0 + 2.0 * REACH) - REACH) * c.size;
    if which == 1u {
        let live = select(0.0, 1.0, c.pressed < RIPPLE);
        px = vec2(c.click_x, c.click_y) + (corner * 2.0 - 1.0) * RIPPLE_REACH * c.size * live;
    }
    var out: Out;
    out.position = vec4(px.x / c.view.x * 2.0 - 1.0, 1.0 - px.y / c.view.y * 2.0, 0.0, 1.0);
    out.p = px - c.at;
    out.from_click = px - vec2(c.click_x, c.click_y);
    out.which = which;
    return out;
}

// whether `p` (from the tip) is in the cursor's own square (the ripple's then drawn with the cursor there)
fn in_cursor(p: vec2<f32>) -> bool {
    let q = p / c.size;
    return all(q >= vec2(-REACH)) && all(q <= vec2(1.0 + REACH));
}

fn edge(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>, d: ptr<function, f32>, s: ptr<function, f32>) {
    let e = b - a;
    let w = p - a;
    let k = w - e * clamp(dot(w, e) / dot(e, e), 0.0, 1.0);
    *d = min(*d, dot(k, k));
    let x = p.y >= a.y;
    let y = p.y < b.y;
    let z = e.x * w.y > e.y * w.x;
    if (x && y && z) || (!x && !y && !z) {
        *s = -*s;
    }
}

fn scale() -> f32 {
    return c.size * (1.0 - 0.08 * c.down);
}

// the distance to the arrow's outline (pixels; inside it is negative), its corners a little round
fn arrow(p: vec2<f32>) -> f32 {
    let k = scale();
    let tip = TIP * k;
    let left = shape(-WING, WING_ALONG) * k;
    let notch = shape(0.0, NOTCH_ALONG) * k;
    let right = shape(WING, WING_ALONG) * k;
    var d = 1e9;
    var s = 1.0;
    edge(p, tip, left, &d, &s);
    edge(p, left, notch, &d, &s);
    edge(p, notch, right, &d, &s);
    edge(p, right, tip, &d, &s);
    return s * sqrt(d) - 0.022 * k;
}

fn to_linear(v: vec3<f32>) -> vec3<f32> {
    return select(pow((v + 0.055) / 1.055, vec3(2.4)), v / 12.92, v <= vec3(0.04045));
}

fn to_gamma(v: vec3<f32>) -> vec3<f32> {
    let x = clamp(v, vec3(0.0), vec3(1.0));
    return select(1.055 * pow(x, vec3(1.0 / 2.4)) - 0.055, x * 12.92, x <= vec3(0.0031308));
}

// the menus' picture at this place (0 to 1 across the view; gamma)
fn menus_at(uv: vec2<f32>) -> vec3<f32> {
    let size = vec2<f32>(textureDimensions(behind));
    let at = clamp(uv * size, vec2(0.0), size - 1.0);
    return textureLoad(behind, vec2<i32>(at), 0).rgb;
}

// where the sheen running down it is (along it, in heights): now and then, quicker over something to click
fn sheen_at() -> f32 {
    return fract(c.time * (0.3 + 0.5 * c.hand)) * 2.2 - 0.5;
}

// the inside, premultiplied: `b`, what's behind it, inverted as the eye sees it (in gamma), cut in two facets like
// ice: the one by its straight side lighter, the other deeper, a fine bright ridge between them
fn inside(p: vec2<f32>, b: vec3<f32>) -> vec4<f32> {
    let a = clamp(0.5 - arrow(p), 0.0, 1.0);
    let k = scale();
    let tip = TIP * k;
    let ridge = shape(0.0, NOTCH_ALONG) * k - tip;
    let w = p - tip;
    let side = (ridge.x * w.y - ridge.y * w.x) / length(ridge);
    let inv = 1.0 - b;
    let lit = mix(inv * 0.8, mix(inv, vec3(1.0), 0.12), smoothstep(-0.6, 0.6, side));
    // (the ridge, fading toward the notch; a sheen down the lighter facet)
    let along = clamp(dot(w, ridge) / dot(ridge, ridge), 0.0, 1.0);
    let line = exp(-side * side / 0.9) * (1.0 - along) * 0.35;
    // (a soft gloss sweeping across it now and then, with the edge's sheen)
    let gloss = exp(-pow(((p.x * 0.6 + p.y) / c.size - sheen_at()) * 4.5, 2.0)) * (0.22 + 0.12 * c.hand);
    let col = mix(mix(lit, vec3(1.0, 0.93, 0.75), line), vec3(1.0, 0.97, 0.88), gloss);
    return vec4(to_linear(col) * a, a);
}

// the edge, its glow and its shadow, premultiplied: from yellow at the tip to orange
fn rim(p: vec2<f32>) -> vec4<f32> {
    let d = arrow(p);
    let px = c.size / 32.0;
    let k = scale();
    let tip = TIP * k;
    // (a crisp line about a pixel and a half wide)
    let wide = max(0.6 * px, 0.6);
    let line = clamp(wide + 0.5 - abs(d), 0.0, 1.0);
    let warm = clamp((p.x + p.y) / (1.2 * c.size), 0.0, 1.0);
    let col = mix(mix(vec3(1.0, 0.82, 0.22), vec3(1.0, 0.5, 0.05), smoothstep(0.0, 0.6, warm)), vec3(0.95, 0.28, 0.02), smoothstep(0.5, 1.0, warm));
    // (a hot glint at the tip)
    let glint = exp(-length(p - tip) / (0.12 * c.size));
    // (a sheen running down it now and then; quicker and brighter over something to click)
    let run = sheen_at();
    let sheen = exp(-pow(((p.x * 0.6 + p.y) / c.size - run) * 6.0, 2.0)) * (0.35 + 0.65 * c.hand);
    let hot = mix(col, vec3(1.0, 0.95, 0.75), clamp(0.3 + 0.6 * glint + 0.7 * sheen, 0.0, 1.0));
    // (brighter over something to click)
    let lit = 0.42 + 0.3 * c.hand + 0.25 * sheen;
    let o = max(d - wide, 0.0) / px;
    let reach = 3.2 + 1.2 * c.hand;
    // (outside only, close and soft, so the inside stays clean)
    let glow = select(lit, 0.0, d < 0.0) * (0.7 * exp(-o * o / (reach * reach * 0.35)) + 0.25 * exp(-o / (reach * 0.8)));
    let fade = smoothstep(0.0, 0.25, 1.0 - o * px / (REACH * c.size));
    let ga = glow * fade;
    var e = vec4(hot * line + col * ga * (1.0 - line), mix(ga * 0.7, 1.0, line));
    // the shadow under it, just down and right, so it stands out on light pictures
    let sd = arrow(p - vec2(0.9, 1.6) * px);
    let shadow = select(0.32 * (1.0 - smoothstep(-1.5 * px, 2.5 * px, sd)), 0.0, d < 0.0) * fade;
    e = e + vec4(0.0, 0.0, 0.0, shadow) * (1.0 - e.a);
    return e;
}

// the click's ripple, premultiplied: a thin ring spreading from where it was clicked, fading as it goes, in the menus'
// highlight green; not over the arrow itself
fn ripple(from_click: vec2<f32>, p: vec2<f32>) -> vec4<f32> {
    let age = c.pressed;
    if age >= RIPPLE {
        return vec4(0.0);
    }
    let px = c.size / 32.0;
    let r = (0.12 + 0.675 * sqrt(age / RIPPLE)) * c.size;
    let ring = clamp(0.9 * px + 0.5 - abs(length(from_click - TIP * scale()) - r), 0.0, 1.0);
    let a = ring * pow(1.0 - age / RIPPLE, 2.0) * 0.85 * clamp(arrow(p) + 0.5, 0.0, 1.0);
    // (mint: about (150, 255, 190) on the screen, written linear)
    return vec4(vec3(0.30, 1.0, 0.52) * a, a);
}

// the cursor's edge with the ripple over it (in the cursor's square); the ripple alone (outside it)
fn rim_and_ripple(in: Out) -> vec4<f32> {
    let r = ripple(in.from_click, in.p);
    if in.which == 1u {
        if in_cursor(in.p) {
            discard;
        }
        return r;
    }
    return r + rim(in.p) * (1.0 - r.a);
}

// drawn over the menus' own picture: the inside, then the edge (blended)
@fragment
fn fs_invert(in: Out) -> @location(0) vec4<f32> {
    return inside(in.p, menus_at(in.position.xy / c.view));
}

@fragment
fn fs_edge(in: Out) -> @location(0) vec4<f32> {
    return rim_and_ripple(in);
}

// over a later camera's picture: copied whole, then the cursor put over it, all in one (not blended: that picture
// is laid over the menus by how see-through it is, so the result stays unpremultiplied)
@vertex
fn vs_full(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let q = vec2(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4(q * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_copy(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(over, vec2<i32>(pos.xy), 0);
}

@fragment
fn fs_over(in: Out) -> @location(0) vec4<f32> {
    let top = textureLoad(over, vec2<i32>(in.position.xy), 0);
    let ta = clamp(top.a, 0.0, 1.0);
    let b = mix(menus_at(in.position.xy / vec2<f32>(textureDimensions(over))), to_gamma(top.rgb), ta);
    let i = inside(in.p, b);
    let e = rim_and_ripple(in);
    let pc = e.rgb + i.rgb * (1.0 - e.a);
    let pa = e.a + i.a * (1.0 - e.a);
    let oa = pa + ta * (1.0 - pa);
    let oc = (pc + top.rgb * ta * (1.0 - pa)) / max(oa, 1e-4);
    return vec4(oc, oa);
}
