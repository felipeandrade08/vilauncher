#![cfg_attr(windows, windows_subsystem = "windows")]

mod app;
mod tasks;
mod theme;
mod widgets;

use vilauncher_core::winutil::message_box;

fn main() {
    // Se algo der muito errado, avisa em vez de fechar calado.
    std::panic::set_hook(Box::new(|info| {
        let msg = format!("O VILAUNCHER encontrou um erro e precisa fechar.\n\n{info}");
        let _ = std::fs::create_dir_all(vilauncher_core::config_dir());
        let _ = std::fs::write(vilauncher_core::config_dir().join("erro.txt"), &msg);
        message_box("VILAUNCHER", &msg);
    }));
    // Uma janela so: se ja estiver aberto, so traz para frente.
    // Depois de se atualizar, o launcher novo espera o antigo fechar.
    let after_update = std::env::args().any(|a| a == "--depois-de-atualizar");
    if after_update {
        let ok = (0..50).any(|_| {
            let free = vilauncher_core::winutil::single_instance("VILAUNCHER", false);
            if !free {
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            free
        });
        if !ok {
            return;
        }
    } else if !vilauncher_core::winutil::single_instance("VILAUNCHER", true) {
        return;
    }
    vilauncher_core::selfupdate::cleanup();
    if let Err(e) = run() {
        message_box(
            "VILAUNCHER",
            &format!("Não foi possível abrir a janela do launcher.\n\nAtualize o driver da placa de vídeo e tente de novo.\n\nDetalhe: {e}"),
        );
    }
}

fn run() -> eframe::Result {
    let icon = egui::IconData { rgba: theme::icon_rgba(64), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("VILAUNCHER")
            .with_inner_size([1180.0, 720.0])
            .with_min_inner_size([980.0, 640.0])
            .with_icon(icon),
        centered: true,
        ..Default::default()
    };
    eframe::run_native("VILAUNCHER", options, Box::new(|cc| Ok(Box::new(app::App::new(cc)))))
}
