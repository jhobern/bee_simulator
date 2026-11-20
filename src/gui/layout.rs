use super::*;

/// Keep the top-left corner stable as content changes; scroll within the viewport.
pub(super) fn window(ctx: &egui::Context, title: &str, width: f32) -> egui::Window<'static> {
    let screen = ctx.content_rect();
    let width = width.min((screen.width() - 24.0).max(100.0));
    egui::Window::new(title)
        .default_pos(screen.min + vec2((screen.width() - width) * 0.5, 32.0))
        .default_width(width)
        .min_width(width)
        .max_width(width)
        .min_height(0.0)
        .max_height((screen.height() - 48.0).max(80.0))
        .collapsible(false)
        .vscroll(true)
}

#[derive(Clone, Copy)]
struct LongSize {
    viewport: Vec2,
    preferred: f32,
    constrained: bool,
    last_height: Option<f32>,
    resizing: bool,
}

pub(super) fn long_window(ctx: &egui::Context, title: &str, width: f32) -> egui::Window<'static> {
    let viewport = ctx.content_rect().size();
    let default = (viewport.y - 80.0).clamp(120.0, 720.0);
    let limit = (viewport.y - 48.0).max(80.0);
    let id = egui::Id::new(("long-window-size", title));
    let rect = ctx.memory(|m| m.area_rect(egui::Id::new(Some(title))));
    let mut size = ctx
        .data(|d| d.get_temp::<LongSize>(id))
        .unwrap_or(LongSize {
            viewport,
            preferred: default,
            constrained: false,
            last_height: None,
            resizing: false,
        });
    let (down, pressed, origin) = ctx.input(|i| {
        (
            i.pointer.any_down(),
            i.pointer.any_pressed(),
            i.pointer.press_origin(),
        )
    });
    let on_edge = rect.zip(origin).is_some_and(|(rect, origin)| {
        rect.expand(6.0).contains(origin)
            && ((origin.y - rect.top()).abs() <= 6.0 || (origin.y - rect.bottom()).abs() <= 6.0)
    });
    let resizing = down && (size.resizing || (pressed && on_edge));
    let user_changed_height = (resizing || size.resizing)
        && size.viewport == viewport
        && rect
            .zip(size.last_height)
            .is_some_and(|(rect, height)| (rect.height() - height).abs() > 1.0);
    if (!size.constrained || user_changed_height)
        && let Some(rect) = rect
    {
        size.preferred = rect.height();
    }
    let restore = size.constrained && viewport.y > size.viewport.y;
    size.constrained = size.preferred > limit + 1.0;
    size.viewport = viewport;
    size.last_height = rect.map(|rect| rect.height());
    size.resizing = resizing;
    ctx.data_mut(|d| d.insert_temp(id, size));
    let window = window(ctx, title, width).default_height(default);
    if restore {
        // Window sizes are outer dimensions. A one-frame minimum restores the
        // pre-cap size without fixing the height during subsequent user drags.
        window.min_height(size.preferred.min(limit))
    } else {
        window
    }
}
