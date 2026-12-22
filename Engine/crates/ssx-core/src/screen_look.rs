//! A port addition for mods: how a screen of the game's looks, as a package describes it (`screen.setLook`). A script
//! runs on a thread of its own and its draws come a frame or more later, over everything: it can't move or colour a
//! screen's own parts in step with them. So it hands over the numbers once, and the menus' drawing goes by them from
//! its next frame on. Left out, a value is the built-in one; a package stopped gives its look back.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

/// A value of a look: a number, a colour (red, green, blue: 0 to 1, as drawn), or texts by name.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Number(f32),
    Colour([f32; 3]),
    Names(BTreeMap<String, String>),
}

/// The screens with a look to set.
pub const SCREENS: &[&str] = &["riderSelect", "riderView"];

trait Field: Copy + PartialEq {
    fn take(v: Value, lo: f32, hi: f32) -> Result<Self, String>;
}
impl Field for f32 {
    fn take(v: Value, lo: f32, hi: f32) -> Result<Self, String> {
        match v {
            Value::Number(n) if (lo..=hi).contains(&n) => Ok(n),
            Value::Number(n) => Err(format!("{n} is not from {lo} to {hi}")),
            _ => Err("a number goes here".into()),
        }
    }
}
impl Field for [f32; 3] {
    fn take(v: Value, lo: f32, hi: f32) -> Result<Self, String> {
        match v {
            Value::Colour(c) if c.iter().all(|x| (lo..=hi).contains(x)) => Ok(c),
            Value::Colour(_) => Err(format!("a colour's parts go from {lo} to {hi}")),
            _ => Err("a colour goes here".into()),
        }
    }
}

macro_rules! look {
    ($(#[$m:meta])* $name:ident { $($(#[$fm:meta])* $field:ident $key:literal: $ty:ty = $default:expr, $lo:literal..$hi:literal;)+ }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct $name { $($(#[$fm])* pub $field: $ty,)+ }
        impl $name {
            pub const BUILT_IN: Self = Self { $($field: $default,)+ };
            pub const KEYS: &[&str] = &[$($key,)+];
            fn set(&mut self, key: &str, v: Value) -> Result<(), String> {
                match key {
                    $($key => self.$field = <$ty as Field>::take(v, $lo, $hi).map_err(|why| format!("{key}: {why}"))?,)+
                    _ => return Err(format!("{key} is no value of this screen's look")),
                }
                Ok(())
            }
            /// How many values differ from the built-in ones.
            pub fn changed(&self) -> usize {
                0 $(+ usize::from(self.$field != Self::BUILT_IN.$field))+
            }
        }
    };
}

look! {
    /// The rider select's list of cards: the highlighted one grown, pinned at the left, its rider's view in it. Lengths
    /// in `...Px` are window pixels; the glows' sizes are a 760 pixel tall card's, and go by its height.
    RiderSelect {
        /// The highlighted card's growth down and across (shares of its portrait's height and width).
        grow "grow": f32 = 0.0, 0.0..1.0;
        widen "widen": f32 = 0.55, 0.0..2.0;
        /// The clear margin at each side of a card's backing picture (a share of its width).
        margin "margin": f32 = 0.117, 0.0..0.4;
        /// Where the highlighted card is pinned: card spacings left of the header's first box, then pixels right.
        pin_nudge "pinNudge": f32 = 0.22, -4.0..4.0;
        pin_shift_px "pinShiftPx": f32 = 20.0, -500.0..500.0;
        /// The whole list moved down, and the perks box over it moved left and down.
        list_drop_px "listDropPx": f32 = 25.0, -500.0..500.0;
        perks_shift_px "perksShiftPx": f32 = 3.0, -500.0..500.0;
        perks_drop_px "perksDropPx": f32 = 2.0, -500.0..500.0;
        /// The rider's view's top in the card: lowered (a share of its height), then raised.
        view_top_drop "viewTopDrop": f32 = 0.035, 0.0..0.5;
        view_top_raise_px "viewTopRaisePx": f32 = 14.0, -200.0..200.0;
        /// The level number's place in the view's corner, its room there (a share of its height) and its colour.
        level_x_px "levelXPx": f32 = 9.0, -200.0..200.0;
        level_y_px "levelYPx": f32 = 6.0, -200.0..200.0;
        level_room "levelRoom": f32 = 0.16, 0.0..4.0;
        level_colour "levelColour": [f32; 3] = [146.0 / 255.0, 254.0 / 255.0, 245.0 / 255.0], 0.0..1.0;
        /// The cards' colours: the highlighted one's inside, edge and glow, the others' edge, and one not loaded yet.
        fill "fill": [f32; 3] = [0.01, 0.28, 0.17], 0.0..1.0;
        edge "edge": [f32; 3] = [0.62, 1.0, 0.88], 0.0..1.0;
        glow "glow": [f32; 3] = [0.13, 0.95, 0.62], 0.0..1.0;
        plain_edge "plainEdge": [f32; 3] = [0.33, 0.62, 0.65], 0.0..1.0;
        blank_fill "blankFill": [f32; 3] = [0.05, 0.16, 0.18], 0.0..1.0;
        /// The highlighted card's glow outside its edge (reach, strength), more of it under the mouse, and inside it.
        glow_reach "glowReach": f32 = 16.0, 0.0..200.0;
        glow_strength "glowStrength": f32 = 0.55, 0.0..1.0;
        glow_hover_reach "glowHoverReach": f32 = 0.8, 0.0..4.0;
        glow_hover_strength "glowHoverStrength": f32 = 0.15, 0.0..1.0;
        inner_glow_reach "innerGlowReach": f32 = 22.0, 0.0..200.0;
        inner_glow_strength "innerGlowStrength": f32 = 0.75, 0.0..1.0;
        edge_width "edgeWidth": f32 = 2.0, 1.0..40.0;
        /// Its slow pulse: the glow's dimmest, and a beat's length in seconds.
        pulse_low "pulseLow": f32 = 0.7, 0.0..1.0;
        pulse_secs "pulseSecs": f32 = 1.6, 0.1..60.0;
        /// Under the mouse: another card's size, and how long a glow takes to come.
        hover_grow "hoverGrow": f32 = 1.04, 1.0..2.0;
        hover_secs "hoverSecs": f32 = 0.15, 0.01..10.0;
        /// The arrows either side: their height (a share of the card's), brightness at rest, how long one stays lit.
        arrow_height "arrowHeight": f32 = 0.045, 0.0..0.5;
        arrow_rest "arrowRest": f32 = 0.45, 0.0..1.0;
        arrow_glow_secs "arrowGlowSecs": f32 = 0.45, 0.01..10.0;
        /// The price of a level: its room under the offer's words (a share of its height).
        prompt_gap "promptGap": f32 = 0.22, -4.0..4.0;
        /// A slide of the list moved several cards by the mouse (a share of the game's own length); the list's fade in
        /// on the way back from the next step.
        quick_slide "quickSlide": f32 = 0.35, 0.05..1.0;
        fade_in_secs "fadeInSecs": f32 = 1.0, 0.01..10.0;
    }
}

look! {
    /// The 3-D rider in the highlighted card and on the gear steps, with its board beside it on the snow. Metres and
    /// radians; the rider stands at the middle, its feet at 0, its right towards minus.
    RiderView {
        /// The camera's angle of view (up and down), and the view's width over its height till one is up.
        fov "fov": f32 = 0.62, 0.1..2.0;
        aspect "aspect": f32 = 0.53, 0.1..10.0;
        /// What the camera takes in: from the board's far edge to here, from the feet to the tallest hair.
        fit_right "fitRight": f32 = 0.47, 0.1..4.0;
        fit_bottom "fitBottom": f32 = -0.02, -2.0..0.5;
        fit_top "fitTop": f32 = 2.06, 1.0..6.0;
        /// Room left round it: all round, beside the board, over the head.
        room "room": f32 = 0.03, 0.0..2.0;
        room_side "roomSide": f32 = 0.06, 0.0..2.0;
        room_top "roomTop": f32 = 0.3, 0.0..2.0;
        /// The rider raised by this much: its origin is about its waist.
        lift "lift": f32 = 0.95, 0.0..3.0;
        /// Where the board stands (its middle, across and front to back), half its width, its end sunk in the floor.
        board_x "boardX": f32 = -0.76, -3.0..-0.2;
        board_z "boardZ": f32 = -0.05, -3.0..3.0;
        board_half_width "boardHalfWidth": f32 = 0.14, 0.0..1.0;
        board_drop "boardDrop": f32 = 0.07, -1.0..1.0;
        /// The light on it: how open its surroundings are, and how bright its glowing parts.
        ambient "ambient": f32 = 0.6, 0.0..1.0;
        glowing "glowing": f32 = 1.0, 0.0..4.0;
        /// The big head and big hands perks' size.
        big_parts "bigParts": f32 = 2.0, 0.5..4.0;
        /// The snow: how far out, its uneven part laid out finely, kept past the camera, its slab's depth, its rounded
        /// edge, how far the feet sink in, its side down out of the view, its colour.
        snow_radius "snowRadius": f32 = 16.0, 4.0..64.0;
        snow_near "snowNear": f32 = 1.5, 0.5..3.0;
        snow_clear "snowClear": f32 = 1.5, 0.0..3.0;
        snow_depth "snowDepth": f32 = 0.22, 0.0..2.0;
        snow_lip "snowLip": f32 = 0.14, 0.01..1.0;
        snow_sink "snowSink": f32 = 0.015, -0.2..0.2;
        snow_side "snowSide": f32 = 8.0, 0.0..64.0;
        snow_colour "snowColour": [f32; 3] = [0.84, 0.9, 0.98], 0.0..1.0;
        /// The camera stays this far over the snow, and no nearer the rider than this.
        over_snow "overSnow": f32 = 0.12, 0.0..1.0;
        nearest "nearest": f32 = 0.35, 0.05..2.0;
        /// Turned by the player: a second of the right stick, its dead zone, a mouse pixel, a drag's first pixels not
        /// counted, how far over it tips.
        turn_stick "turnStick": f32 = 3.0, 0.0..20.0;
        stick_dead_zone "stickDeadZone": f32 = 0.2, 0.0..0.9;
        turn_drag "turnDrag": f32 = 0.01, 0.0..0.2;
        drag_slop "dragSlop": f32 = 4.0, 0.0..100.0;
        max_tilt "maxTilt": f32 = 1.5, 0.0..1.55;
        /// Zoomed: a wheel notch, a second of a trigger, its limits (shares of the camera's own distance).
        zoom_notch "zoomNotch": f32 = 1.12, 1.0..4.0;
        zoom_trigger "zoomTrigger": f32 = 2.5, 1.0..20.0;
        min_zoom "minZoom": f32 = 0.3, 0.1..1.0;
        max_zoom "maxZoom": f32 = 1.6, 1.0..4.0;
        /// Moved across and up: a mouse pixel, a second of the stick, how far.
        pan_drag "panDrag": f32 = 0.004, 0.0..0.1;
        pan_stick "panStick": f32 = 1.2, 0.0..20.0;
        max_pan "maxPan": f32 = 1.2, 0.0..4.0;
        /// How fast the view goes to a new place (a second: what's left goes as e^-rate).
        move_rate "moveRate": f32 = 9.0, 0.5..100.0;
    }
}

/// A rider's standing loop by its name (`dlc...`, a retro rider, falls back to its original's), as a package names them.
pub type Loops = Arc<BTreeMap<String, String>>;

struct Set<T> {
    owner: String,
    look: T,
}
static RIDER_SELECT: RwLock<Option<Set<RiderSelect>>> = RwLock::new(None);
/// The rider view's look and the standing loops a package named.
type ViewSet = Set<(RiderView, Option<Loops>)>;
static RIDER_VIEW: RwLock<Option<ViewSet>> = RwLock::new(None);

/// The 3-D rider's look now, and the standing loops a package named (None: the built-in ones).
pub fn rider_view() -> RiderView {
    RIDER_VIEW.read().ok().and_then(|s| s.as_ref().map(|s| s.look.0)).unwrap_or(RiderView::BUILT_IN)
}
pub fn rider_loops() -> Option<Loops> {
    RIDER_VIEW.read().ok().and_then(|s| s.as_ref().and_then(|s| s.look.1.clone()))
}

fn keep<T>(at: &RwLock<Option<Set<T>>>, owner: &str, screen: &str, look: T) -> Result<(), String> {
    let mut s = at.write().map_err(|_| "the look can't be set")?;
    if let Some(o) = s.as_ref().filter(|o| o.owner != owner) {
        return Err(format!("{screen}'s look is {}'s", o.owner));
    }
    *s = Some(Set { owner: owner.to_string(), look });
    Ok(())
}

fn drop_owned<T>(at: &RwLock<Option<Set<T>>>, owner: &str) {
    if let Ok(mut s) = at.write()
        && s.as_ref().is_some_and(|o| o.owner == owner)
    {
        *s = None;
    }
}

/// The rider select's look now.
pub fn rider_select() -> RiderSelect {
    RIDER_SELECT.read().ok().and_then(|s| s.as_ref().map(|s| s.look)).unwrap_or(RiderSelect::BUILT_IN)
}

/// `owner`'s look of `screen`, in whole (what it leaves out is the built-in): how many values differ from the built-in
/// ones. One package has it at a time: the first.
pub fn set(owner: &str, screen: &str, values: &[(String, Value)]) -> Result<usize, String> {
    match screen {
        "riderSelect" => {
            let mut look = RiderSelect::BUILT_IN;
            for (k, v) in values {
                look.set(k, v.clone())?;
            }
            keep(&RIDER_SELECT, owner, screen, look)?;
            Ok(look.changed())
        }
        "riderView" => {
            let (mut look, mut loops) = (RiderView::BUILT_IN, None);
            for (k, v) in values {
                match (k.as_str(), v) {
                    ("loops", Value::Names(n)) => loops = Some(Arc::new(n.clone())),
                    ("loops", _) => return Err("loops: names and their animations go here".into()),
                    _ => look.set(k, v.clone())?,
                }
            }
            keep(&RIDER_VIEW, owner, screen, (look, loops))?;
            Ok(look.changed())
        }
        _ => Err(format!("{screen} has no look to set (those that have: {})", SCREENS.join(", "))),
    }
}

/// `owner`'s looks given back (it stopped).
pub fn give_back(owner: &str) {
    drop_owned(&RIDER_SELECT, owner);
    drop_owned(&RIDER_VIEW, owner);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_is_checked_whole_kept_by_its_owner_and_given_back() {
        let v = |k: &str, v| (k.to_string(), v);
        assert!(set("a", "globe", &[]).is_err());
        assert!(set("a", "riderSelect", &[v("widen", Value::Number(0.6)), v("nothing", Value::Number(1.0))]).is_err());
        assert!(set("a", "riderSelect", &[v("widen", Value::Number(f32::NAN))]).is_err());
        assert!(set("a", "riderSelect", &[v("glow", Value::Number(1.0))]).is_err());
        assert_eq!(rider_select(), RiderSelect::BUILT_IN, "a refused look changes nothing");
        assert_eq!(set("a", "riderSelect", &[v("widen", Value::Number(0.6))]), Ok(1));
        assert!(set("b", "riderSelect", &[]).is_err(), "another package's");
        assert_eq!(rider_select().widen, 0.6);
        assert_eq!(set("a", "riderSelect", &[]), Ok(0), "what a new look leaves out is the built-in");
        give_back("b");
        assert!(set("b", "riderSelect", &[]).is_err());
        give_back("a");
        assert_eq!(set("b", "riderSelect", &[]), Ok(0));
        give_back("b");
    }

    #[test]
    fn the_rider_view_takes_numbers_and_loops_by_name() {
        let v = |k: &str, v| (k.to_string(), v);
        let names = Value::Names([("zoe".to_string(), "ssx:anim/a/b".to_string())].into());
        assert!(set("c", "riderView", &[v("loops", Value::Number(1.0))]).is_err());
        assert!(set("c", "riderView", &[v("fov", names.clone())]).is_err());
        assert!(rider_loops().is_none());
        assert_eq!(set("c", "riderView", &[v("fov", Value::Number(0.5)), v("loops", names)]), Ok(1));
        assert_eq!(rider_view().fov, 0.5);
        assert_eq!(rider_loops().unwrap().get("zoe").map(String::as_str), Some("ssx:anim/a/b"));
        give_back("c");
        assert_eq!(rider_view(), RiderView::BUILT_IN);
        assert!(rider_loops().is_none());
    }
}
