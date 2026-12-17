//! Local system fonts only. A path being readable does not imply its font
//! can display the consent, comparison, and revocation controls.
use ab_glyph::{Font, FontRef};
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::{fs::File, io::Read};

const MAX_FONT_BYTES: u64 = 64 * 1024 * 1024;
const LATIN: &str = "LinkMe 0123456789";
const CHINESE: &str =
    "中文邀请加入核对数字一致拒绝断开请求预览分享者观看者确认停止展示关闭授权撤销结束本机";
const UI: &[(&str, &[u32])] = if cfg!(windows) {
    &[
        (r"C:\Windows\Fonts\msyh.ttc", &[0]),
        (r"C:\Windows\Fonts\msyh.ttf", &[0]),
        (r"C:\Windows\Fonts\Deng.ttf", &[0]),
        (r"C:\Windows\Fonts\simhei.ttf", &[0]),
    ]
} else {
    &[
        // Prefer the Simplified Chinese face in standard Noto collections.
        (
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            &[2, 0],
        ),
        ("/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc", &[2, 0]),
        (
            "/usr/share/fonts/opentype/noto/NotoSansCJKsc-Regular.otf",
            &[0],
        ),
        ("/usr/share/fonts/truetype/wqy/wqy-microhei.ttc", &[0]),
        ("/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc", &[0]),
    ]
};
const MONO: &[&str] = if cfg!(windows) {
    &[
        r"C:\Windows\Fonts\CascadiaMono.ttf",
        r"C:\Windows\Fonts\consola.ttf",
    ]
} else {
    &[
        "/usr/share/fonts/truetype/jetbrains-mono/JetBrainsMono-Regular.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
        "/usr/share/fonts/truetype/ubuntu/UbuntuMono-R.ttf",
    ]
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) enum Language {
    #[default]
    EnglishOnly,
    FontHelp,
    English,
    Chinese,
}

impl Language {
    pub(crate) fn english(self) -> bool {
        self != Self::Chinese
    }
    pub(crate) fn button(self) -> &'static str {
        match self {
            Self::Chinese => "EN",
            Self::English => "中文",
            Self::EnglishOnly => "Language",
            Self::FontHelp => "Close tip",
        }
    }
    pub(crate) fn toggle(&mut self) {
        *self = match self {
            Self::Chinese => Self::English,
            Self::English => Self::Chinese,
            Self::EnglishOnly => Self::FontHelp,
            Self::FontHelp => Self::EnglishOnly,
        };
    }
    pub(crate) fn tip(self) -> Option<&'static str> {
        (self == Self::FontHelp).then_some(if cfg!(windows) {
            "Chinese needs a supported font. Add Microsoft YaHei or DengXian in Windows, then restart LinkMe. You can keep using English."
        } else {
            "Chinese needs a supported font. Add Noto Sans CJK or WenQuanYi Micro Hei to your system, then restart LinkMe. You can keep using English."
        })
    }
    #[cfg(test)]
    pub(crate) fn with_fonts(english: bool) -> Self {
        if english {
            Self::English
        } else {
            Self::Chinese
        }
    }
}

fn read_font(path: &str) -> Option<Vec<u8>> {
    let f = File::open(path).ok()?;
    let metadata = f.metadata().ok()?;
    if !metadata.is_file() || !(1..=MAX_FONT_BYTES).contains(&metadata.len()) {
        return None;
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    f.take(MAX_FONT_BYTES + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 == metadata.len()).then_some(bytes)
}
fn face(bytes: &[u8], indices: &[u32], chinese: bool) -> Option<u32> {
    indices.iter().copied().find(|&index| {
        let Ok(font) = FontRef::try_from_slice_and_index(bytes, index) else {
            return false;
        };
        let height = font.height_unscaled();
        let covers = |text: &str| {
            text.chars().all(|ch| {
                let glyph = font.glyph_id(ch);
                let advance = font.h_advance_unscaled(glyph);
                glyph.0 != 0 && advance.is_finite() && advance > 0.
            })
        };
        height.is_finite() && height > 0. && covers(LATIN) && (!chinese || covers(CHINESE))
    })
}

fn candidate(path: &str, indices: &[u32], chinese: bool) -> Option<FontData> {
    let data = read_font(path)?;
    let index = face(&data, indices, chinese)?;
    let mut selected = FontData::from_owned(data);
    selected.index = index;
    Some(selected)
}

pub(crate) fn setup_typography(ctx: &egui::Context) -> Language {
    let Some(chinese) = UI
        .iter()
        .find_map(|(path, indices)| candidate(path, indices, true))
    else {
        // Retain the complete bundled egui defaults, including the mono face.
        return Language::EnglishOnly;
    };
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("linkme_ui".into(), chinese);
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "linkme_ui".into());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push("linkme_ui".into());
    if let Some(mono) = MONO.iter().find_map(|path| candidate(path, &[0], false)) {
        fonts.font_data.insert("linkme_mono".into(), mono);
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "linkme_mono".into());
    }
    ctx.set_fonts(fonts);
    Language::Chinese
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_bytes_missing_faces_and_latin_only_do_not_unlock_chinese() {
        for data in [&[][..], &[0u8; 64], b"not a font"] {
            assert!(face(data, &[0, 2], true).is_none());
        }
        let defaults = FontDefinitions::default();
        let base = defaults.families[&FontFamily::Proportional]
            .first()
            .unwrap();
        let data = defaults.font_data[base].font.as_ref();
        assert_eq!(face(data, &[u32::MAX], false), None);
        assert_eq!(face(data, &[2, 0], false), Some(0));
        assert_eq!(face(data, &[2, 0], true), None);
    }

    #[test]
    fn system_font_mode_requires_consent_and_stop_glyphs() {
        let ctx = egui::Context::default();
        let language = setup_typography(&ctx);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            ctx.fonts(|fonts| {
                for family in [FontFamily::Proportional, FontFamily::Monospace] {
                    let id = egui::FontId::new(16., family);
                    for ch in LATIN.chars() {
                        assert!(fonts.has_glyph(&id, ch), "missing Latin glyph: {ch}");
                    }
                    if language == Language::Chinese {
                        for ch in CHINESE.chars() {
                            assert!(fonts.has_glyph(&id, ch), "missing Chinese glyph: {ch}");
                        }
                    }
                }
            });
        });
        println!("SYSTEM_LANGUAGE_MODE {language:?}");
    }
}
