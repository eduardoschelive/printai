//! The font used for text drawings: Inter SemiBold (SIL Open Font License,
//! see `assets/Inter-LICENSE.txt`), embedded so text looks the same on screen
//! and in the exported image on any machine.

pub const TEXT_FONT: &[u8] = include_bytes!("../assets/Inter-SemiBold.ttf");

/// The egui font family text drawings use.
pub const TEXT_FAMILY: &str = "annotation";

/// Font setup for an overlay's egui context: the UI font (if given) and the
/// text-drawing font.
pub fn font_definitions(ui_font: Option<&[u8]>) -> egui::FontDefinitions {
    use std::sync::Arc;
    let mut fonts = egui::FontDefinitions::default();
    if let Some(ui) = ui_font {
        fonts.font_data.insert(
            "ui".to_owned(),
            Arc::new(egui::FontData::from_owned(ui.to_vec())),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "ui".to_owned());
    }
    fonts.font_data.insert(
        TEXT_FAMILY.to_owned(),
        Arc::new(egui::FontData::from_static(TEXT_FONT)),
    );
    fonts.families.insert(
        egui::FontFamily::Name(TEXT_FAMILY.into()),
        vec![TEXT_FAMILY.to_owned()],
    );
    fonts
}
