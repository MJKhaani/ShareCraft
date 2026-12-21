//! All application-owned surfaces derive from the persisted dark_theme choice.
#[derive(Clone, Copy, Debug)]
pub struct Colors {
    pub drop_zone: u32,
    pub online: u32,
    pub scrim: u32,
    pub bg: u32,
    pub panel: u32,
    pub rail: u32,
    pub raised: u32,
    pub border: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub focus: u32,
    pub error: u32,
    pub avatars: [u32; 6],
}
impl Colors {
    pub fn new(midnight: bool) -> Self {
        if midnight {
            Self {
                drop_zone: 0x152540,
                online: 0x42df99,
                scrim: 0x030814b0,
                bg: 0x0b1120,
                panel: 0x111c30,
                rail: 0x10192b,
                raised: 0x203453,
                border: 0x40526d,
                text: 0xf3f7ff,
                muted: 0xb4c2d9,
                accent: 0x225ce0,
                on_accent: 0xffffff,
                focus: 0x92beff,
                error: 0xff98a5,
                avatars: [0x225ce0, 0x067568, 0x8146af, 0xb73b62, 0xa14f1f, 0x43618a],
            }
        } else {
            Self {
                drop_zone: 0xf0f5ff,
                online: 0x0ca65a,
                scrim: 0x16295155,
                bg: 0xffffff,
                panel: 0xffffff,
                rail: 0xedf3ff,
                raised: 0xe0ebff,
                border: 0xc4d0e2,
                text: 0x101832,
                muted: 0x475772,
                accent: 0x094def,
                on_accent: 0xffffff,
                focus: 0x104ace,
                error: 0xb81d3c,
                avatars: [0x094def, 0x06695e, 0x743da6, 0xae3459, 0x994416, 0x385475],
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn luminance(color: u32) -> f64 {
        let channel = |shift: u32| {
            let v = ((color >> shift) & 255) as f64 / 255.;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
    }
    #[test]
    fn readable_in_every_theme() {
        let check = |a, b| {
            let (x, y) = (luminance(a), luminance(b));
            assert!(
                (x.max(y) + 0.05) / (x.min(y) + 0.05) >= 4.5,
                "{a:x} on {b:x}"
            );
        };
        for c in [Colors::new(false), Colors::new(true)] {
            for surface in [c.bg, c.panel, c.rail, c.raised] {
                for ink in [c.text, c.muted, c.focus, c.error] {
                    check(ink, surface);
                }
            }
            for surface in c.avatars.into_iter().chain([c.accent]) {
                check(c.on_accent, surface);
            }
        }
    }
}
