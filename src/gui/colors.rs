use egui::{Color32, Ui, Visuals};

fn luminance(color: Color32) -> f32 {
    let linear = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn backgrounds(visuals: &Visuals) -> [Color32; 3] {
    let bg = visuals.window_fill();
    let stripe = visuals.faint_bg_color;
    let blend = |fg: u8, bg: u8| {
        (f32::from(fg) + f32::from(bg) * (1.0 - f32::from(stripe.a()) / 255.0)).min(255.0) as u8
    };
    [
        bg,
        visuals.extreme_bg_color,
        Color32::from_rgb(
            blend(stripe.r(), bg.r()),
            blend(stripe.g(), bg.g()),
            blend(stripe.b(), bg.b()),
        ),
    ]
}

fn for_theme(visuals: &Visuals, color: Color32) -> Color32 {
    let backgrounds = backgrounds(visuals);
    let end = if visuals.dark_mode { 255.0 } else { 0.0 };
    for step in 0..=20 {
        let t = step as f32 / 20.0;
        let channel = |v: u8| (f32::from(v) * (1.0 - t) + end * t).round() as u8;
        let candidate =
            Color32::from_rgb(channel(color.r()), channel(color.g()), channel(color.b()));
        if backgrounds.iter().all(|&bg| contrast(candidate, bg) >= 4.5) {
            return candidate;
        }
    }
    visuals.text_color()
}

pub(super) fn readable(ui: &Ui, color: Color32) -> Color32 {
    for_theme(ui.visuals(), color)
}

pub(super) fn configure(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        style.visuals.weak_text_color = Some(for_theme(&style.visuals, Color32::from_gray(140)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readout_colors_remain_readable_on_light_dark_and_striped_backgrounds() {
        for visuals in [Visuals::light(), Visuals::dark()] {
            for tint in [
                Color32::from_rgb(220, 220, 225),
                Color32::LIGHT_GREEN,
                Color32::LIGHT_RED,
                Color32::YELLOW,
                Color32::from_rgb(150, 220, 170),
                Color32::from_gray(140),
            ] {
                let text = for_theme(&visuals, tint);
                for bg in backgrounds(&visuals) {
                    assert!(contrast(text, bg) >= 4.5, "{text:?} on {bg:?}");
                }
            }
        }
    }
}
