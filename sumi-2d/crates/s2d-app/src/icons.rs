//! Gambas' icons (`Utils.IconFile`, `IconImage`): its "colors" family, built in (`icons/`, listed in
//! `icon_list.rs`). On a dark background the black of the lines becomes a light grey (not white, which tires
//! the eye), and the family's cyan and blue are dimmed, as Gambas does.
//!
//! To add one: copy it from GambasCAD's `.hidden/svg/colors` to `icons/` and add its line to `icon_list.rs`.

use std::collections::HashMap;
use std::sync::OnceLock;

#[path = "icon_list.rs"]
mod list;

/// The icon's SVG for a dark background (`IconImage`'s replacements)
fn for_dark(svg: &str) -> String {
    with_fonts(&svg.replace("#00ffff", "#0050a0").replace("#0000ff", "#004080").replace("#000000", "#c0c0c0"))
}

/// The fonts each text asks for, then common ones: the renderer takes `sans-serif` for Arial, which Linux
/// seldom has, and draws no text at all without its font (as for MULTI TEXT, the dimensions' figures)
fn with_fonts(svg: &str) -> String {
    const KEY: &str = "font-family:";
    let mut out = String::with_capacity(svg.len() + 256);
    let mut rest = svg;
    while let Some(i) = rest.find(KEY) {
        let after = &rest[i + KEY.len()..];
        let end = after.find([';', '"', '\'']).unwrap_or(after.len());
        out.push_str(&rest[..i + KEY.len()]);
        out.push_str(&after[..end]);
        out.push_str(",'DejaVu Sans',Ubuntu,'Liberation Sans',Arial");
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

fn table() -> &'static HashMap<&'static str, &'static [u8]> {
    static T: OnceLock<HashMap<&'static str, &'static [u8]>> = OnceLock::new();
    T.get_or_init(|| list::ICONS.iter().copied().collect())
}

/// An icon by its name ("draw-line"), ready for a dark background; None if it isn't built in.
pub fn icon(name: &str) -> Option<egui::ImageSource<'static>> {
    let raw = table().get(name)?;
    let svg = for_dark(&String::from_utf8_lossy(raw));
    Some(egui::ImageSource::Bytes { uri: format!("bytes://icons/{name}.svg").into(), bytes: egui::load::Bytes::Shared(svg.into_bytes().into()) })
}

/// A tool button with an icon (Gambas' `tbnCreator`): `on` shows it pressed; one sumi-2d lacks is greyed with
/// its hover text saying so. A clicked button gives the focus back (else Enter, which tools take, would press it
/// again).
pub fn button(ui: &mut egui::Ui, name: &str, tip: &str, enabled: bool, on: bool, size: f32) -> egui::Response {
    let img = match icon(name) {
        Some(src) => egui::Image::new(src),
        None => return ui.add_enabled(enabled, egui::Button::new(name).selected(on)).on_hover_text(tip),
    }
    .fit_to_exact_size(egui::Vec2::splat(size));
    let img = if enabled { img } else { img.tint(egui::Color32::from_rgba_unmultiplied(200, 200, 200, 170)) };
    let b = if on {
        egui::Button::image(img).fill(crate::theme::PRESSED).stroke(egui::Stroke::new(1.0, crate::theme::ACCENT))
    } else {
        egui::Button::image(img).frame(true).frame_when_inactive(false)
    };
    let r = ui.add_enabled(enabled, b);
    let r = if enabled { r.on_hover_text(tip) } else { r.on_disabled_hover_text(tip) };
    if r.clicked() {
        r.surrender_focus();
    }
    r
}

/// A button for what Gambas has and sumi-2d not yet: greyed, saying so
pub fn missing(ui: &mut egui::Ui, name: &str, tip: &str, size: f32) -> egui::Response {
    button(ui, name, &format!("{tip}\n({})", crate::i18n::tr("not in sumi-2d yet")), false, false, size)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_is_an_svg() {
        for (name, raw) in list::ICONS {
            assert!(String::from_utf8_lossy(raw).contains("<svg"), "{name}");
        }
        assert!(icon("draw-line").is_some() && icon("nothing").is_none());
        assert_eq!(for_dark("stroke=\"#000000\" fill=\"#00ffff\""), "stroke=\"#c0c0c0\" fill=\"#0050a0\"");
        assert_eq!(with_fonts("font-family:sans-serif;x"), "font-family:sans-serif,'DejaVu Sans',Ubuntu,'Liberation Sans',Arial;x");
    }
}
