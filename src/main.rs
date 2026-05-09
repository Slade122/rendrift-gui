mod api;
mod app;
mod jobs;
mod operations;
mod settings;
mod theme;

fn main() {
    let rt = tokio::runtime::Runtime::new().expect("Failed to create Tokio runtime");
    let _guard = rt.enter();

    // Generate a simple 32x32 icon: dark bg + green diamond
    let icon = {
        let size = 32usize;
        let mut rgba = vec![0u8; size * size * 4];
        let cx = size as f32 / 2.0;
        let cy = size as f32 / 2.0;
        let r = size as f32 / 2.0 - 2.0;
        for y in 0..size {
            for x in 0..size {
                let i = (y * size + x) * 4;
                let dx = (x as f32 - cx).abs();
                let dy = (y as f32 - cy).abs();
                // Background: slate-900
                rgba[i] = 15;
                rgba[i + 1] = 23;
                rgba[i + 2] = 42;
                rgba[i + 3] = 255;
                // Diamond: green-500 (#22c55e)
                if dx + dy < r {
                    rgba[i] = 34;
                    rgba[i + 1] = 197;
                    rgba[i + 2] = 94;
                    rgba[i + 3] = 255;
                }
            }
        }
        std::sync::Arc::new(egui::viewport::IconData {
            rgba,
            width: size as u32,
            height: size as u32,
        })
    };

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rendrift")
            .with_inner_size([1200.0, 750.0])
            .with_min_inner_size([900.0, 560.0])
            .with_icon(icon),
        ..Default::default()
    };

    eframe::run_native(
        "Rendrift",
        options,
        Box::new(|cc| Ok(Box::new(app::RendriftApp::new(cc)))),
    )
    .expect("Failed to start rendrift-gui");
}
