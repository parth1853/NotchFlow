// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::color_tools::{self, Rgb};
use crate::services::updater::{self, CURRENT_VERSION};

#[derive(Debug, Clone)]
pub struct WhatsNewItem {
    pub glyph: &'static str,
    pub color: Rgb,
    pub title: &'static str,
    pub text: &'static str,
}

#[derive(Debug, Clone)]
pub struct WhatsNewRelease {
    pub version: (u32, u32, u32),
    pub items: Vec<WhatsNewItem>,
}

pub fn releases() -> Vec<WhatsNewRelease> {
    vec![
        WhatsNewRelease {
            version: (1, 2, 1),
            items: vec![WhatsNewItem {
                glyph: "\u{E895}",
                color: color_tools::parse_hex_color("#30D158").unwrap(),
                title: "Native Rust & DirectComposition engine",
                text: "Rewritten in native Rust with Direct2D & DirectComposition for ultra-low memory (~10 MB), instant startup, and zero CPU readback during animations.",
            }],
        },
        WhatsNewRelease {
            version: (1, 2, 0),
            items: vec![
                WhatsNewItem {
                    glyph: "\u{E9D5}",
                    color: color_tools::parse_hex_color("#30D158").unwrap(),
                    title: "To-Do list",
                    text: "A new page for quick tasks. Type, press Enter, tick them off. Saved on this PC.",
                },
                WhatsNewItem {
                    glyph: "\u{E70B}",
                    color: color_tools::parse_hex_color("#FFD60A").unwrap(),
                    title: "Notes",
                    text: "A scratch pad in the island that saves as you type. Press Esc to give the keyboard back.",
                },
                WhatsNewItem {
                    glyph: "\u{E8B3}",
                    color: color_tools::parse_hex_color("#64D2FF").unwrap(),
                    title: "Smoother animations",
                    text: "Switching between Dynamic Island and notch now morphs, and hiding or showing the island shrinks it into the top edge and back.",
                },
                WhatsNewItem {
                    glyph: "\u{E707}",
                    color: color_tools::parse_hex_color("#5AC8FA").unwrap(),
                    title: "Your town in Weather",
                    text: "With \"My location\", the weather page now shows where you are instead of \"My location\".",
                },
                WhatsNewItem {
                    glyph: "\u{E765}",
                    color: color_tools::parse_hex_color("#FF9F0A").unwrap(),
                    title: "Hide shortcut works everywhere",
                    text: "If another app already uses the shortcut, the island still responds to it, and Settings tells you.",
                },
                WhatsNewItem {
                    glyph: "\u{E789}",
                    color: color_tools::parse_hex_color("#BF5AF2").unwrap(),
                    title: "What's new",
                    text: "This window, after every update. Find it again in Settings > Updates.",
                },
            ],
        },
    ]
}

pub fn releases_since(since: Option<(u32, u32, u32)>) -> Vec<WhatsNewRelease> {
    let mut list: Vec<WhatsNewRelease> = releases()
        .into_iter()
        .filter(|r| since.is_none_or(|s| r.version > s) && r.version <= CURRENT_VERSION)
        .collect();
    list.sort_by(|a, b| b.version.cmp(&a.version));
    if list.is_empty() {
        if let Some(first) = releases().into_iter().next() {
            list.push(first);
        }
    }
    list
}

pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    updater::parse_version(s)
}
