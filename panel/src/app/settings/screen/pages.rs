//! The lines of the screen settings pages. The same list paints a page and
//! answers its taps. Rows the page paints itself, such as the brightness
//! slider and the power segments, stay blank here.
use super::{Effect, Preferences, EFFECTS, NEVER, OFF_DELAYS, SAVERS, SAVER_DELAYS};
use crate::locale::{Key, Locale};
use crate::nav::Page;
use air_ui::widget::{
    list::{Item, Line, List, Tone},
    Button,
};

/// What a tap on a line of the screen pages does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open another page.
    Open(Page),
    /// Show the battery level in percent.
    Percent,
    /// Wrap around when turning past the last reading.
    Wrap,
    Effect(Effect),
    /// Turn the screen off at night.
    Night,
    /// Edit the start or the end of the night window.
    EditNight {
        from: bool,
    },
    /// The screen-off delay on external power or on battery.
    OffDelay {
        adapter: bool,
        minutes: u32,
    },
    Saver(u8),
    AddonSaver(u64),
    SaverDelay(u32),
    /// Show the chosen screensaver now.
    PreviewSaver,
}

pub fn effect_name(effect: Effect) -> Key {
    match effect {
        Effect::Slide => Key::EffectSlide,
        Effect::Cover => Key::EffectCover,
        Effect::Parallax => Key::EffectParallax,
    }
}

fn saver_name(saver: u8) -> Key {
    [
        Key::AnalogClock,
        Key::FlipClock,
        Key::FlipClockWithReadings,
        Key::Eyes,
    ][saver as usize]
}

/// A delay in minutes, in words.
pub(crate) fn interval(locale: Locale, m: u32) -> String {
    match m {
        NEVER => locale.text(Key::Never).into(),
        1 => locale.text(Key::OneMinute).into(),
        _ => locale.text(Key::Minutes).replace("{n}", &m.to_string()),
    }
}

/// The lines of a screen settings page, or `None` for other pages.
pub fn list(
    page: Page,
    prefs: &Preferences,
    savers: &[(u64, &str)],
) -> Option<List<'static, Action>> {
    let locale = prefs.locale;
    let clock = |m: u16| {
        prefs
            .clock
            .localized_time(locale, (m / 60) as u8, (m % 60) as u8)
    };
    let link = |name: Key, value: String, action| {
        Item::new(
            Line::Link {
                name: locale.text(name),
                value,
            },
            action,
        )
    };
    let switch = |name: Key, on, action| {
        Item::new(
            Line::Switch {
                name: locale.text(name),
                on,
                available: true,
            },
            action,
        )
    };
    let choice = |name: String, chosen, action| {
        Item::new(
            Line::Choice {
                name,
                detail: "",
                chosen,
            },
            action,
        )
    };
    let note = |name: Key| {
        Item::still(Line::Note {
            text: locale.text(name).into(),
            tone: Tone::Muted,
        })
    };
    let blank = || Item::still(Line::Blank);
    let mut items = Vec::new();
    match page {
        Page::Screen => {
            // The brightness switch and slider.
            items.extend([blank(), blank()]);
            items.push(link(
                Key::ScreenSaver,
                String::new(),
                Action::Open(Page::Saver),
            ));
            items.push(link(
                Key::AutoScreenOff,
                String::new(),
                Action::Open(Page::AutoOff),
            ));
            items.push(switch(
                Key::ShowBatteryPercent,
                prefs.percent,
                Action::Percent,
            ));
        }
        Page::Navigation => {
            items.push(switch(Key::WrapAround, prefs.wrap, Action::Wrap));
            items.push(note(Key::TurnEffect));
            for effect in EFFECTS {
                items.push(choice(
                    locale.text(effect_name(effect)).into(),
                    prefs.effect == effect,
                    Action::Effect(effect),
                ));
            }
        }
        Page::AutoOff => {
            let period = if prefs.night {
                format!("{} - {}", clock(prefs.from), clock(prefs.to))
            } else {
                String::new()
            };
            items.push(link(Key::AtNight, period, Action::Open(Page::Night)));
            items.push(link(
                Key::PluggedIn,
                interval(locale, prefs.adapter_min),
                Action::Open(Page::OffTimer(true)),
            ));
            items.push(link(
                Key::OnBattery,
                interval(locale, prefs.battery_min),
                Action::Open(Page::OffTimer(false)),
            ));
        }
        Page::Night => {
            items.push(switch(Key::AutoScreenOff, prefs.night, Action::Night).key("night"));
            if prefs.night {
                items.push(
                    link(
                        Key::NightFrom,
                        clock(prefs.from),
                        Action::EditNight { from: true },
                    )
                    .key("from")
                    .under("night"),
                );
                items.push(
                    link(
                        Key::NightUntil,
                        clock(prefs.to),
                        Action::EditNight { from: false },
                    )
                    .key("until")
                    .under("night"),
                );
            }
        }
        Page::OffTimer(adapter) => {
            // The power source segments.
            items.push(blank());
            let current = if adapter {
                prefs.adapter_min
            } else {
                prefs.battery_min
            };
            for minutes in OFF_DELAYS {
                items.push(choice(
                    interval(locale, minutes),
                    minutes == current,
                    Action::OffDelay { adapter, minutes },
                ));
            }
        }
        Page::Saver | Page::SaverStyle => {
            let addon = savers
                .iter()
                .copied()
                .find(|(id, _)| prefs.addon_saver_id == 0 || *id == prefs.addon_saver_id)
                .filter(|_| prefs.addon_saver);
            let kind = prefs.saver_kind();
            if page == Page::SaverStyle {
                for saver in SAVERS {
                    items.push(choice(
                        locale.text(saver_name(saver)).into(),
                        addon.is_none() && kind == saver,
                        Action::Saver(saver),
                    ));
                }
                for &(id, name) in savers {
                    items.push(choice(
                        name.into(),
                        addon.is_some_and(|(selected, _)| selected == id),
                        Action::AddonSaver(id),
                    ));
                }
            } else {
                items.push(link(
                    Key::StartAfter,
                    interval(locale, prefs.saver_min),
                    Action::Open(Page::SaverTimer),
                ));
                let name = addon.map_or_else(|| locale.text(saver_name(kind)), |(_, name)| name);
                items.push(link(
                    Key::SaverStyle,
                    name.into(),
                    Action::Open(Page::SaverStyle),
                ));
                if let Some(view) =
                    super::options::View::for_saver(kind).filter(|_| addon.is_none())
                {
                    items.push(link(
                        Key::Settings,
                        String::new(),
                        Action::Open(Page::SaverOptions(view)),
                    ));
                }
                // Keep Preview in the footer even when this style has no settings.
                items.resize_with(5, blank);
                items.push(Item::new(
                    Line::Button {
                        text: locale.text(Key::Preview),
                        kind: Button::Secondary,
                        enabled: true,
                    },
                    Action::PreviewSaver,
                ));
            }
        }
        Page::SaverTimer => {
            for minutes in SAVER_DELAYS {
                items.push(choice(
                    interval(locale, minutes),
                    minutes == prefs.saver_min,
                    Action::SaverDelay(minutes),
                ));
            }
        }
        _ => return None,
    }
    Some(List::new(crate::settings::LIST_ROWS, items))
}
