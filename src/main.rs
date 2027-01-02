#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod startup;

use fulgur::fulgur;
use fulgur::shared_state::ExternalOpenFile;
use fulgur::state::LaunchClaim;
use gpui_kit::BorrowAppContext;
use gpui_kit::component::notification::NotificationType;
use parking_lot::Mutex;
use startup::{
    Assets, create_window, hand_over_or_claim_session, is_launcher_flag, is_read_only_requested,
    launch_forward, report_window_creation_failure, url_to_path,
};
use std::{ffi::OsString, path::PathBuf, sync::Arc};
#[cfg(not(target_env = "msvc"))]
use tikv_jemallocator::Jemalloc;

#[cfg(not(target_env = "msvc"))]
#[global_allocator]
static GLOBAL: Jemalloc = Jemalloc;

fn main() {
    // A portable build keeps every file next to the executable. It must switch before
    // anything resolves the configuration directory (logger, settings, single instance,
    // AUMID), and it never falls back to the user profile when that folder is unusable.
    #[cfg(feature = "portable")]
    if let Err(e) = fulgur::utils::portable::enable() {
        fulgur::utils::startup_error::report_fatal_startup_error(&e.to_string());
        std::process::exit(1);
    }

    // On Windows, set the Application User Model ID before any window is created
    // so that the taskbar button and the jump list share the same AUMID.
    #[cfg(target_os = "windows")]
    fulgur::utils::jump_list::set_app_user_model_id();

    // Collect CLI args once so we can strip the dev-only `-d <path>` flag
    // before the rest of main() interprets them as file paths. `args_os` keeps
    // file names that are not valid Unicode, which `args` would panic on.
    #[cfg_attr(not(debug_assertions), allow(unused_mut))]
    let mut args: Vec<OsString> = std::env::args_os().collect();

    // Dev-only `-d <path>` flag for development only
    #[cfg(debug_assertions)]
    if let Some(pos) = args.iter().position(|a| a == "-d")
        && pos + 1 < args.len()
    {
        let dev_dir = PathBuf::from(args.remove(pos + 1));
        args.remove(pos);
        fulgur::utils::paths::set_config_dir_override(dev_dir);
    }

    match fulgur::utils::logger::init() {
        Ok(()) => fulgur::utils::logger::install_panic_hook(),
        Err(e) => eprintln!("Failed to initialize logger: {e}"),
    }
    let fulgur::settings::StartupSettings {
        mut settings,
        is_first_run,
        load_problem: settings_load_problem,
    } = fulgur::settings::Settings::load_for_startup();
    let debug_mode = settings.app_settings.debug_mode;
    fulgur::utils::logger::set_debug_mode(debug_mode);
    let current_version = env!("CARGO_PKG_VERSION");
    log::info!("=== Fulgur v{current_version} Starting ===");
    log::info!("Platform: {}", std::env::consts::OS);
    log::info!("Architecture: {}", std::env::consts::ARCH);
    // Before any menu, window or notification is built, so they start in the right language.
    fulgur::i18n::init_locale(settings.app_settings.ui_language.as_deref());
    log::info!("Command-line arguments: {args:?}");
    if args.len() > 1 {
        log::debug!("File to open from command-line: {}", args[1].display());
    }
    let read_only = is_read_only_requested(&args);
    let cli_file_paths: Vec<PathBuf> = args
        .iter()
        .skip(1)
        .filter_map(|arg| {
            if is_launcher_flag(arg) {
                return None;
            }
            let path = PathBuf::from(arg);
            if path.exists() && path.is_file() {
                Some(path)
            } else {
                if !arg.is_empty() {
                    log::warn!("Invalid or non-existent file argument");
                }
                None
            }
        })
        .collect();

    // A launch while Fulgur already runs is handed to that instance, which opens the files
    // or runs the command in its last focused window, instead of starting a second process
    // that would restore the same session. Otherwise this process claims the session now,
    // so that of several launches started together only one becomes the running instance.
    let forward = launch_forward(std::env::consts::OS, &args, !cli_file_paths.is_empty());
    let session_lock = match hand_over_or_claim_session(forward, &cli_file_paths, read_only) {
        LaunchClaim::HandedOver => return,
        LaunchClaim::Start(session_lock) => session_lock,
    };
    // Only the instance that keeps running cleans up, so a forwarding launch never touches
    // the temporary files of the running instance's writes.
    if let Ok(config_dir) = fulgur::utils::paths::config_dir() {
        fulgur::utils::atomic_write::cleanup_orphan_temp_files(&config_dir);
    }

    // Closing the last window quits on every platform: macOS would otherwise keep a
    // windowless app running, with nothing left to open a new window from.
    let app = gpui_kit::application()
        .with_assets(Assets)
        .with_quit_mode(gpui_kit::QuitMode::LastWindowClosed);
    // Files to open from outside the app (open events, command-line arguments, other
    // instances) are queued here and the wake channel asks the app to deliver them.
    let pending_files: Arc<Mutex<Vec<ExternalOpenFile>>> = Arc::new(Mutex::new(
        cli_file_paths
            .into_iter()
            .map(|path| ExternalOpenFile { path, read_only })
            .collect(),
    ));
    let pending_files_clone = pending_files.clone();
    let (open_request_tx, mut open_request_rx) = futures::channel::mpsc::unbounded::<()>();
    let open_url_wake = open_request_tx.clone();
    app.on_open_urls(move |urls: Vec<String>| {
        log::debug!("Received {} file URL(s) from macOS open event", urls.len());
        let file_paths: Vec<PathBuf> = urls.iter().filter_map(|url| url_to_path(url)).collect();

        if file_paths.is_empty() {
            log::warn!("No valid file paths from macOS open event");
            return;
        }
        log::debug!(
            "Processing {} valid file(s) from macOS open event",
            file_paths.len()
        );
        {
            let mut pending = pending_files_clone.lock();
            // A read-only session locks these through `read_only_session` when they open.
            pending.extend(file_paths.into_iter().map(|path| ExternalOpenFile {
                path,
                read_only: false,
            }));
            log::debug!(
                "Added files to pending queue, total pending: {}",
                pending.len()
            );
        }
        let _ = open_url_wake.unbounded_send(());
    });
    app.run(move |cx| {
        // Must be set before any window opens or any system notification is posted: Windows keys
        // the notification center off the AppUserModelID, and drops notifications without it.
        cx.set_app_identity(fulgur::utils::portable::app_user_model_id(), "Fulgur");

        // This must be called before using any GPUI Kit features.
        // It also claims the app-wide system-notification response handler, so Fulgur must not
        // call `cx.on_system_notification_response` itself: gpui keeps only the last one.
        gpui_kit::init(cx);

        // Register an HTTP client so the GPUI image loader can fetch Markdown
        // preview images; this one also serves `file://localhost/` URLs for local images.
        cx.set_http_client(std::sync::Arc::new(
            crate::fulgur::utils::http::FileAwareHttpClient::new(),
        ));
        if is_first_run {
            let appearance = cx.window_appearance();
            let is_dark = matches!(
                appearance,
                gpui_kit::WindowAppearance::Dark | gpui_kit::WindowAppearance::VibrantDark
            );
            settings.app_settings.theme = if is_dark {
                "Default Dark".into()
            } else {
                "Default Light".into()
            };
            log::info!(
                "First run: OS appearance is {:?}, applying theme \"{}\"",
                appearance,
                settings.app_settings.theme
            );
        }
        fulgur::Fulgur::init(cx, &mut settings);
        let (windows_state, state_db) =
            match fulgur::state::WindowsState::load_with_db(session_lock) {
                Ok((state, db)) => (Some(state).filter(|ws| !ws.windows.is_empty()), Some(db)),
                Err(e) => {
                    log::error!("Failed to open the session state database: {e}");
                    (None, None)
                }
            };
        // Capture per-window bounds before moving the snapshot into shared state,
        // so window creation can position each window without the snapshot.
        let restore_bounds: Vec<fulgur::state::SerializedWindowBounds> = windows_state
            .as_ref()
            .map_or_default(|ws| ws.windows.iter().map(|w| w.window_bounds.clone()).collect());
        let mut shared_state = fulgur::shared_state::SharedAppState::new(
            settings,
            pending_files.clone(),
            windows_state,
            state_db,
        );
        shared_state.read_only_session = read_only;
        cx.set_global(shared_state);
        if let Some(problem) = settings_load_problem {
            cx.global::<fulgur::shared_state::SharedAppState>().notify(
                fulgur::shared_state::AppNotification::foreground(
                    NotificationType::Error,
                    problem.user_message(),
                ),
            );
        }
        cx.set_global(fulgur::window_manager::WindowManager::new());
        fulgur::window_manager::WindowManager::register_window_closed_cleanup(cx);
        // Start the single-instance IPC listener now that SharedAppState is registered.
        // We grab the two arcs from the global so there's a single source of truth,
        // and store the Drop-owned worker back on it so the listener has an owner.
        #[cfg(any(windows, unix))]
        cx.update_global::<fulgur::shared_state::SharedAppState, _>(|shared, _| {
            let pf = shared.pending_files_from_macos.clone();
            let pic = shared.pending_ipc_commands.clone();
            shared.ipc_listener =
                fulgur::utils::single_instance::start_ipc_listener(pf, pic, open_request_tx);
        });
        #[cfg(not(any(windows, unix)))]
        drop(open_request_tx);
        // Each wake delivers the queued requests to the last focused window, outside of
        // any render pass. Requests arriving before a window exists stay queued until
        // `create_window` delivers them.
        cx.spawn(async move |cx| {
            use futures::StreamExt;
            while open_request_rx.next().await.is_some() {
                cx.update(fulgur::Fulgur::deliver_external_open_requests);
            }
        })
        .detach();
        fulgur::Fulgur::register_app_quit_state_save(cx);
        fulgur::window_manager::system_menus::init(cx);
        fulgur::Fulgur::register_app_menus_observer(cx);
        fulgur::shared_state::spawn_notification_consumer(cx);
        fulgur::Fulgur::spawn_startup_update_check(cx);
        if restore_bounds.is_empty() {
            log::info!("No saved state, creating initial window");
            cx.spawn(async move |cx| {
                if let Err(e) = create_window(cx, 0, None).await {
                    report_window_creation_failure(0, false, &e, cx);
                }
            })
            .detach();
        } else {
            log::info!("Restoring {} saved window(s)", restore_bounds.len());
            for (index, window_bounds) in restore_bounds.into_iter().enumerate() {
                let saved_bounds = Some(window_bounds);
                cx.spawn(async move |cx| {
                    if let Err(e) = create_window(cx, index, saved_bounds.as_ref()).await {
                        report_window_creation_failure(index, true, &e, cx);
                    }
                })
                .detach();
            }
        }
    });
}
