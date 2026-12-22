mod commands;
mod discovery;
mod game;
mod handoff;
mod launch;
mod packs;
mod registry;
mod settings;
mod updates;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must be registered first. A second launch brings back the running launcher, even when hidden during a game.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| commands::show_main_window(app)))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            commands::get_state,
            commands::save_settings,
            commands::pick_game_dir,
            commands::discover,
            commands::discover_online,
            commands::query_server,
            commands::join_server,
            commands::check_update,
            commands::install_update,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
