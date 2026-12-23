//! Settings -> Dock: the cards for the sizes that may differ from the Dock's own: the left and right side islands', and one per
//! display for the Dock on that display.
//!
//! Each carries a slider (50%-150% in 5% steps, matching `size_slider.rs`) with a compact "same as" switch directly beneath it:
//! when the switch is on (default), the slider is frozen and non-interactive so the size follows the main Dock size. A display's
//! override is an entry of `dock_display_sizes` (no entry: it inherits), with a switch for the side islands to follow it.

use std::rc::Rc;

use gpui_kit::assets::IconName as L;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use rf_win::dock::size_live as live;

use crate::settings::{self, DockDisplaySize, Settings};
use crate::settings_view::{SliderSpec, button, card as setting_card, hg_focus, slider_dragged, slider_for, slider_frozen, switch};
use crate::t;
use crate::theme::Palette;

use super::host::DockDisplay;

/// Slider IDs (0..=4 are HyperGlass, 5 is `dock_size`, 7..=9 are used by other sliders).
const ID_SIDE_SIZE: usize = 6;
/// The first display's slider; the next display has the next ID.
const ID_DISPLAY_BASE: usize = 16;

const MIN_PCT: u8 = (live::MIN / 10) as u8;
const MAX_PCT: u8 = (live::MAX / 10) as u8;
const STEP_PCT: u8 = (live::STEP / 10) as u8;

fn pct_to_pos(val: u8) -> u8 {
    let clamped = val.clamp(MIN_PCT, MAX_PCT);
    ((clamped - MIN_PCT) + STEP_PCT / 2) / STEP_PCT
}

fn pos_to_pct(pos: u8) -> u8 {
    (MIN_PCT + pos.saturating_mul(STEP_PCT)).min(MAX_PCT)
}

type Get = Rc<dyn Fn(&Settings) -> u8>;
type SetSize = Rc<dyn Fn(&mut Settings, u8)>;
type SetSame = Rc<dyn Fn(&mut Settings, bool)>;

/// One size that follows the Dock's own until its switch is turned off.
struct Follower {
    slider: usize,
    reset_id: ElementId,
    switch_id: ElementId,
    title: String,
    desc: &'static str,
    same_label: &'static str,
    same: bool,
    size: Get,
    set_size: SetSize,
    set_same: SetSame,
}

fn side(s: &Settings) -> Follower {
    Follower {
        slider: ID_SIDE_SIZE,
        reset_id: "dock-side-size-reset".into(),
        switch_id: "dock-side-same".into(),
        title: t!("Yan ada boyutu").to_string(),
        desc: t!("Sol ve sağ adaların boyutunu Dock'tan bağımsız olarak ayarlayın."),
        same_label: t!("Dock ile aynı"),
        same: s.dock_side_same,
        size: Rc::new(|s: &Settings| if s.dock_side_same { dock_pct(s) } else { s.dock_side_size }),
        set_size: Rc::new(|s: &mut Settings, v: u8| s.dock_side_size = v),
        set_same: Rc::new(|s: &mut Settings, v: bool| s.dock_side_same = v),
    }
}

/// The card of the display number `index` (0 is the primary one).
fn display(s: &Settings, index: usize, d: &DockDisplay) -> Follower {
    let mut title = t!("Ekran {n}: {w} × {h}, {s}")
        .replace("{n}", &(index + 1).to_string())
        .replace("{w}", &d.width.to_string())
        .replace("{h}", &d.height.to_string())
        .replace("{s}", &crate::i18n::pct(d.scale_pct as f32));
    if d.primary {
        title.push(' ');
        title.push_str(t!("(ana)"));
    }
    let (size_key, set_key, same_key) = (d.key.clone(), d.key.clone(), d.key.clone());
    Follower {
        slider: ID_DISPLAY_BASE + index,
        reset_id: ("dock-display-reset", index).into(),
        switch_id: ("dock-display-same", index).into(),
        title,
        desc: t!("Bu ekrandaki Dock'un boyutunu ayrıca ayarlayın."),
        same_label: t!("Varsayılanla aynı"),
        same: !s.dock_display_sizes.contains_key(&d.key),
        size: Rc::new(move |s: &Settings| s.dock_display_sizes.get(&size_key).map_or_else(|| dock_pct(s), |o| o.size)),
        set_size: Rc::new(move |s: &mut Settings, v: u8| {
            if let Some(o) = s.dock_display_sizes.get_mut(&set_key) {
                o.size = v;
            }
        }),
        set_same: Rc::new(move |s: &mut Settings, v: bool| set_display_same(s, &same_key, v)),
    }
}

/// "Same as default" of one display: on removes its entry; off makes one at the Dock's present size, so nothing jumps.
fn set_display_same(s: &mut Settings, key: &str, same: bool) {
    if same {
        s.dock_display_sizes.remove(key);
    } else if !s.dock_display_sizes.contains_key(key) {
        let size = dock_pct(s);
        s.dock_display_sizes.insert(key.to_string(), DockDisplaySize { size, sides_follow: true });
    }
}

/// The Dock's own size in percent, within the range of these sliders.
fn dock_pct(s: &Settings) -> u8 {
    ((u32::from(s.dock_size.permille()) + 5) / 10).clamp(u32::from(MIN_PCT), u32::from(MAX_PCT)) as u8
}

/// The "Side islands follow this size" row of an overridden display (none while it inherits).
fn sides_row(p: &Palette, s: &Settings, index: usize, key: &str) -> Option<AnyElement> {
    let on = s.dock_display_sizes.get(key)?.sides_follow;
    let id: ElementId = ("dock-display-sides", index).into();
    let toggle = if s.dock_enabled {
        let key = key.to_string();
        switch(id, p, on, move |_, cx| {
            settings::update(cx, |s| {
                if let Some(o) = s.dock_display_sizes.get_mut(&key) {
                    o.sides_follow = !on;
                }
            })
        })
    } else {
        div().opacity(0.45).child(switch(id, p, on, |_, _| {})).into_any_element()
    };
    Some(
        h_flex()
            .gap_2()
            .items_center()
            .child(div().text_xs().text_color(p.text_secondary).child(t!("Yan adalar bu boyutu izlesin")))
            .child(toggle)
            .into_any_element(),
    )
}

/// Renders the "Side islands size" card and the displays' size cards on the Dock settings page (directly below `Dock size`). The
/// displays get cards when there is more than one, or when the only one already has an override.
pub(crate) fn card(p: &Palette, s: &Settings, cx: &mut App) -> AnyElement {
    let mut cards = vec![follower_card(p, s, side(s), None, cx)];
    let displays = super::host::dock_displays(cx);
    let many = displays.len() > 1;
    for (index, d) in displays.iter().enumerate() {
        if many || s.dock_display_sizes.contains_key(&d.key) {
            let sides = sides_row(p, s, index, &d.key);
            cards.push(follower_card(p, s, display(s, index, d), sides, cx));
        }
    }
    v_flex().w_full().gap_2().children(cards).into_any_element()
}

fn follower_card(p: &Palette, s: &Settings, f: Follower, extra: Option<AnyElement>, cx: &mut App) -> AnyElement {
    let live_dock = s.dock_enabled;
    let same = f.same;
    let slider_live = live_dock && !same;
    let pct = (f.size)(s).clamp(MIN_PCT, MAX_PCT);
    let pos = pct_to_pos(pct);

    let track = if slider_live {
        let focus = hg_focus(cx, f.slider);
        let dragging = slider_dragged(cx, f.slider);
        let (get, size, set) = (f.size.clone(), f.size.clone(), f.set_size.clone());
        let spec = SliderSpec {
            id: f.slider,
            max: live::POSITIONS,
            big: 4,
            get: Rc::new(move |cx| pct_to_pos(get(cx.global::<Settings>()))),
            apply: Rc::new(move |pos, cx| {
                let next = pos_to_pct(pos);
                if size(cx.global::<Settings>()) != next {
                    settings::update_live(cx, |s| set(s, next));
                }
            }),
            release: Some(Rc::new(|cx| settings::update(cx, |_| {}))),
        };
        slider_for(spec, p, pos, focus, dragging)
    } else {
        slider_frozen(p, pos, live::POSITIONS)
    };

    let reset_btn: AnyElement = if slider_live {
        let (size, set) = (f.size.clone(), f.set_size.clone());
        button(f.reset_id, p, t!("Sıfırla"), move |_, cx| {
            if size(cx.global::<Settings>()) != 100 {
                settings::update(cx, |s| set(s, 100));
            }
        })
    } else {
        div()
            .h(px(30.))
            .px_3()
            .flex()
            .items_center()
            .rounded(crate::theme::RADIUS_SM)
            .border_1()
            .border_color(p.border)
            .text_sm()
            .text_color(p.text_secondary)
            .opacity(0.45)
            .child(t!("Sıfırla"))
            .into_any_element()
    };

    let next_same = !same;
    let same_toggle: AnyElement = if live_dock {
        let set = f.set_same.clone();
        switch(f.switch_id.clone(), p, same, move |_, cx| settings::update(cx, |s| set(s, next_same)))
    } else {
        div().opacity(0.45).child(switch(f.switch_id, p, same, |_, _| {})).into_any_element()
    };

    let control = v_flex()
        .gap_1p5()
        .items_end()
        .child(
            h_flex()
                .gap_3()
                .items_center()
                .child(track)
                .child(
                    div()
                        .w(px(44.))
                        .flex_shrink_0()
                        .text_right()
                        .text_sm()
                        .text_color(p.text_secondary)
                        .when(!slider_live, |d| d.opacity(0.5))
                        .child(crate::i18n::pct(f32::from(pct))),
                )
                .child(reset_btn),
        )
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(div().text_xs().text_color(p.text_secondary).child(f.same_label))
                .child(same_toggle),
        )
        .children(extra)
        .into_any_element();

    let el = setting_card(p, L::Maximize, &f.title, Some(f.desc), control);
    if live_dock {
        el
    } else {
        div().opacity(0.55).child(el).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    // (not `super::*`: the glob of gpui_kit up there brings a `test` of its own that would shadow `#[test]`)
    use super::{ID_DISPLAY_BASE, ID_SIDE_SIZE, Settings, dock_pct, pct_to_pos, pos_to_pct, set_display_same};

    #[test]
    fn slider_id_is_after_dock_size() {
        assert!(ID_SIDE_SIZE > super::super::size_slider::SLIDER_ID);
        // (7..=9 belong to other sliders)
        assert!(ID_DISPLAY_BASE > 9 && ID_DISPLAY_BASE > ID_SIDE_SIZE);
    }

    #[test]
    fn a_display_override_starts_at_the_dock_size_and_goes_away() {
        let mut s = Settings::default();
        set_display_same(&mut s, "a", false);
        let o = &s.dock_display_sizes["a"];
        assert_eq!(o.size, dock_pct(&s));
        assert!(o.sides_follow);
        assert!(!s.dock_display_sizes.contains_key("b"));
        set_display_same(&mut s, "a", true);
        assert!(s.dock_display_sizes.is_empty());
    }

    #[test]
    fn side_size_slider_positions_round_trip() {
        for pct in (super::MIN_PCT..=super::MAX_PCT).step_by(usize::from(super::STEP_PCT)) {
            let pos = pct_to_pos(pct);
            assert_eq!(pos_to_pct(pos), pct);
        }
        assert_eq!(pct_to_pos(super::MAX_PCT), super::live::POSITIONS);
    }
}
