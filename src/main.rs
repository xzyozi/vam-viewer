use eframe::egui;
use tracing_subscriber::EnvFilter;

use vam_viewer::app::VamViewerApp;

fn main() -> eframe::Result {
    // ログは標準エラー (stderr) へ出力し、標準出力 (stdout) を汚染しない
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([800.0, 500.0]),
        renderer: eframe::Renderer::Wgpu,
        ..Default::default()
    };

    eframe::run_native(
        "vam-viewer",
        native_options,
        Box::new(|cc| Ok(Box::new(VamViewerApp::new(cc)))),
    )
}
