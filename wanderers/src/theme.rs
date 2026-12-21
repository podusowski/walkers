//! How the app itself looks, apart from the map.

use egui::Context;

/// Applied once, when the app starts.
pub fn apply(ctx: &Context) {
    ctx.all_styles_mut(|style| {
        style.visuals.window_shadow.offset = [2, 3];
        style.visuals.popup_shadow.offset = [1, 2];
    });
}
