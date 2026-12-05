use gtk::prelude::*;
use gtk::Application;
use omaflac::ui::theme::ThemeManager;
use omaflac::ui::MainWindow;
use omaflac::updater::Updater;

use std::cell::RefCell;
use std::rc::Rc;

fn print_help() {
    println!(
        "OmaFLAC {} — Audiophile Desktop Music Player for Omarchy Linux",
        Updater::display_version()
    );
    println!();
    println!("USAGE:");
    println!("  omaflac                  Launch the GTK4 desktop application");
    println!("  omaflac --version, -v    Print version and Git build revision");
    println!("  omaflac check-update     Check GitHub for available updates");
    println!("  omaflac update [--force] Download, compile, and install the latest version");
    println!("  omaflac --help, -h       Print this help message");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(first) = args.first().map(|s| s.as_str()) {
        match first {
            "--version" | "-v" | "-V" | "version" => {
                println!("OmaFLAC {}", Updater::display_version());
                return;
            }
            "check-update" | "--check-update" => {
                std::process::exit(Updater::run_cli_check());
            }
            "update" | "--update" | "self-update" => {
                let force = args.iter().any(|a| a == "--force" || a == "-f");
                std::process::exit(Updater::run_cli_update(force));
            }
            "--help" | "-h" | "help" => {
                print_help();
                return;
            }
            other => {
                eprintln!("Unknown option or command: {}", other);
                eprintln!();
                print_help();
                std::process::exit(2);
            }
        }
    }

    // Default to GTK4's hardware-accelerated OpenGL renderer unless explicitly overridden,
    // avoiding GskVulkanRenderer swapchain/staging hangs during 60 FPS visualizer playback on Wayland/Hyprland.
    if std::env::var_os("GSK_RENDERER").is_none() {
        std::env::set_var("GSK_RENDERER", "gl");
    }

    // Initialize and run the GTK4 application
    let app = Application::builder()
        .application_id("io.github.jonecat.omaflac")
        .flags(gtk::gio::ApplicationFlags::NON_UNIQUE)
        .build();

    let window_holder: Rc<RefCell<Option<Rc<MainWindow>>>> = Rc::new(RefCell::new(None));
    let holder = Rc::clone(&window_holder);
    app.connect_activate(move |app| {
        if let Some(ref existing) = *holder.borrow() {
            existing.present();
            return;
        }
        ThemeManager::init();
        let main_window = MainWindow::new(app);
        main_window.present();
        *holder.borrow_mut() = Some(main_window);
    });

    app.run_with_args(&Vec::<String>::new());
}
