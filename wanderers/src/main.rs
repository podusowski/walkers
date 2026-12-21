mod app;
mod ask;
mod basemaps;
mod browser;
mod guesses;
mod journal;
mod overlay;
mod panel;
mod postcard;
mod scan;
mod theme;
mod thumbnails;

use app::Wanderers;

fn main() -> Result<(), eframe::Error> {
    env_logger::init();

    // Such as the top of a folder of photos.
    let path = match std::env::args_os().nth(1).map(Into::into) {
        Some(path) => journal::in_folder(path),
        None => match journal::default_path() {
            Some(path) => path,
            None => {
                eprintln!("Could not tell where to keep the journal, pass a path explicitly.");
                std::process::exit(1);
            }
        },
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Wanderers")
            .with_inner_size([1024., 768.]),
        ..Default::default()
    };

    eframe::run_native(
        "wanderers",
        options,
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            walkers::install_renderer(cc.wgpu_render_state.as_ref());
            Ok(Box::new(Wanderers::new(cc.egui_ctx.to_owned(), path)))
        }),
    )
}
