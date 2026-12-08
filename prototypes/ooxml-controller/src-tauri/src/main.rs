use eframe::egui;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mode = args
        .iter()
        .find_map(|arg| arg.strip_prefix("--mode="))
        .unwrap_or("controller");

    match mode {
        "agent" => {
            // Minimal lifecycle check: an Agent-style launch must not initialise
            // Tauri or WebView2. The production Agent runtime is not in this
            // prototype.
            println!("PROTOTYPE_MODE=agent tauri_initialised=false");
        }
        "egui" => {
            let auto_close = args.iter().any(|arg| arg == "--auto-close");
            run_egui_lifecycle_check(auto_close);
        }
        "controller" | "tauri" => presentator_ooxml_prototype_lib::run(),
        other => {
            eprintln!("unknown --mode={other}; expected controller, tauri, egui or agent");
            std::process::exit(2);
        }
    }
}

struct EguiLifecycleCheck {
    auto_close: bool,
    frames: u32,
}

impl eframe::App for EguiLifecycleCheck {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Presentator one-EXE lifecycle check");
            ui.label("This window is egui/eframe in the same executable as the Tauri controller.");
            ui.label("Close it and launch the same EXE with --mode=controller.");
            ui.monospace(format!("auto_close={}", self.auto_close));
        });
        if self.auto_close {
            self.frames += 1;
            if self.frames > 2 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

fn run_egui_lifecycle_check(auto_close: bool) {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Presentator OOXML - egui lifecycle check")
            .with_inner_size([720.0, 360.0]),
        ..Default::default()
    };
    let result = eframe::run_native(
        "Presentator OOXML - egui lifecycle check",
        options,
        Box::new(move |_cc| {
            Ok(Box::new(EguiLifecycleCheck {
                auto_close,
                frames: 0,
            }))
        }),
    );
    if let Err(error) = result {
        eprintln!("egui lifecycle check failed: {error}");
        std::process::exit(1);
    }
}
