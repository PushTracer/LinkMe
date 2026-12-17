use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
pub(crate) fn setup_typography(ctx: &egui::Context) -> bool {
    let mut fonts = FontDefinitions::default();

    // Unified clean sans-serif (Chinese + Latin share identical weight & baseline!)
    let ui_candidates: &[&str] = if cfg!(windows) {
        &[
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\msyh.ttf",
            r"C:\Windows\Fonts\Deng.ttf",
            r"C:\Windows\Fonts\simhei.ttf",
        ]
    } else {
        &[
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-zenhei.ttc",
        ]
    };

    let mono_candidates: &[&str] = if cfg!(windows) {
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

    let mut ui_loaded = false;
    for path in ui_candidates {
        if let Ok(data) = std::fs::read(path) {
            fonts
                .font_data
                .insert("linkme_ui".to_owned(), FontData::from_owned(data));
            // Insert at index 0 so Latin & Chinese render with one clean unified typeface!
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .insert(0, "linkme_ui".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("linkme_ui".to_owned());
            ui_loaded = true;
            break;
        }
    }

    for path in mono_candidates {
        if let Ok(data) = std::fs::read(path) {
            fonts
                .font_data
                .insert("linkme_mono".to_owned(), FontData::from_owned(data));
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, "linkme_mono".to_owned());
            break;
        }
    }

    if ui_loaded {
        ctx.set_fonts(fonts);
    }
    ui_loaded
}
