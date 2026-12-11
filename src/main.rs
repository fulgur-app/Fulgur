#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use fulgur::fulgur;
use fulgur::shared_state::ExternalOpenFile;
use gpui_kit::component::notification::NotificationType;
use gpui_kit::{AssetSource, BorrowAppContext, SharedString};
use parking_lot::Mutex;
use rust_embed::RustEmbed;
use std::{
    borrow::Cow,
    ffi::{OsStr, OsString},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
#[cfg(not(target_env = "msvc"))]
use tikv_jemallocator::Jemalloc;

#[cfg(not(target_env = "msvc"))]
#[global_allocator]
static GLOBAL: Jemalloc = Jemalloc;

#[derive(RustEmbed)]
#[folder = "./assets"]
#[include = "icons/**/*.svg"]
#[include = "icon_square.png"]
#[include = "icon.png"]
#[include = "icon.icns"]
#[include = "icon.ico"]
pub struct Assets;

impl AssetSource for Assets {
    /// Load an asset from the assets folder
    ///
    /// ### Arguments
    /// - `path`: The path to the asset
    ///
    /// ### Returns
    /// - `Result<Option<Cow<'static, [u8]>>>`: The asset data if found, otherwise None
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if path.is_empty() {
            return Ok(None);
        }
        if let Some(data) = Self::get(path) {
            return Ok(Some(data.data));
        }
        let path_without_prefix = path.strip_prefix("assets/").unwrap_or(path);
        if path_without_prefix != path
            && let Some(data) = Self::get(path_without_prefix)
        {
            return Ok(Some(data.data));
        }
        Ok(None)
    }

    /// List all assets in the assets folder
    ///
    /// ### Arguments
    /// - `path`: The path to the assets
    ///
    /// ### Returns
    /// - `Result<Vec<SharedString>>`: The list of assets
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        Ok(Self::iter()
            .filter_map(|p| p.starts_with(path).then(|| p.into()))
            .collect())
    }
}

/// Return whether the string begins with an explicit URL scheme (e.g. `http:`).
///
/// ### Arguments
/// - `input`: The candidate string.
///
/// ### Returns
/// - `true`: The string starts with a URL scheme of two or more characters.
/// - `false`: The string is a bare path, a Windows drive path, or otherwise schemeless.
fn has_url_scheme(input: &str) -> bool {
    let Some(colon) = input.find(':') else {
        return false;
    };
    let scheme = &input[..colon];
    scheme.len() >= 2
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// Resolve an open request (a `file://` URL or a bare path) to a `PathBuf`.
///
/// ### Arguments
/// - `input`: The URL or path to resolve (e.g., `file:///Users/user/file.txt`
///   or `/Users/user/file.txt`).
///
/// ### Returns
/// - `Some(PathBuf)`: An absolute path to an existing file.
/// - `None`: The scheme was not `file`, decoding failed, or the target is not an absolute existing file.
fn url_to_path(input: &str) -> Option<PathBuf> {
    let path = if let Some(encoded) = input.strip_prefix("file://") {
        match urlencoding::decode(encoded) {
            Ok(decoded) => PathBuf::from(decoded.into_owned()),
            Err(e) => {
                log::error!("Failed to decode file URL: {e}");
                return None;
            }
        }
    } else if has_url_scheme(input) {
        log::warn!("Rejecting non-file URL scheme in open request");
        return None;
    } else {
        PathBuf::from(input)
    };
    if path.is_absolute() && path.is_file() {
        Some(path)
    } else {
        log::warn!("Open request did not resolve to an absolute existing file");
        None
    }
}

/// Command-line flag opening every file of the session in read-only mode.
const READ_ONLY_FLAG: &str = "--read-only";

/// Command-line flags Fulgur interprets instead of opening them as files.
const LAUNCHER_FLAGS: [&str; 3] = ["--new-tab", "--new-window", READ_ONLY_FLAG];

/// Whether a command-line argument is a Fulgur flag rather than a file path.
///
/// ### Arguments
/// - `arg`: The command-line argument to classify
///
/// ### Returns
/// - `true`: The argument is a flag and must not be opened as a file
/// - `false`: The argument should be treated as a file path
fn is_launcher_flag(arg: &OsStr) -> bool {
    LAUNCHER_FLAGS.iter().any(|flag| arg == *flag)
}

/// Whether the command line asks for a read-only session.
///
/// ### Arguments
/// - `args`: The full command line, including the program name at index 0
///
/// ### Returns
/// - `true`: The read-only flag is present after the program name
/// - `false`: The read-only flag is absent
fn is_read_only_requested(args: &[OsString]) -> bool {
    args.iter().skip(1).any(|arg| arg == READ_ONLY_FLAG)
}

/// What a launch hands to an already-running Fulgur instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LaunchForward {
    /// Ask the running instance to open a new tab (Windows jump list task).
    NewTab,
    /// Ask the running instance to open a new window (Windows jump list task).
    NewWindow,
    /// Ask the running instance to bring its window to the front.
    Focus,
    /// Forward the command-line files to the running instance.
    Files,
    /// Start without contacting another instance.
    Start,
}

/// Decide what a launch hands to an already-running instance.
///
/// ### Arguments
/// - `os`: The target operating system, as reported by `std::env::consts::OS`
/// - `args`: The full command line, including the program name at index 0
/// - `has_files`: Whether the command line names at least one existing file
///
/// ### Returns
/// - `LaunchForward`: The message for the running instance, or `Start`
fn launch_forward(os: &str, args: &[OsString], has_files: bool) -> LaunchForward {
    let has_flag = |flag: &str| args.iter().skip(1).any(|arg| arg == flag);
    match os {
        "windows" if has_flag("--new-tab") => LaunchForward::NewTab,
        "windows" if has_flag("--new-window") => LaunchForward::NewWindow,
        "windows" | "linux" | "macos" if has_files => LaunchForward::Files,
        "windows" | "linux" | "macos" => LaunchForward::Focus,
        _ => LaunchForward::Start,
    }
}

/// Longest wait for a running instance that owns the session but is not listening yet.
const RUNNING_INSTANCE_STARTUP_GRACE: Duration = Duration::from_secs(3);

/// Pause between two hand-over attempts while the running instance starts.
const HAND_OVER_RETRY_INTERVAL: Duration = Duration::from_millis(100);

/// Hand a launch to the running instance, waiting for it if it is still starting.
///
/// ### Arguments
/// - `forward`: What to hand over, from `launch_forward`
/// - `files`: The command-line files, sent for `LaunchForward::Files`
/// - `read_only`: Whether the running instance must open `files` read-only
///
/// ### Returns
/// - `true`: The running instance received the launch, this process must exit
/// - `false`: No instance received it, this process must start normally
fn hand_over_to_running_instance(
    forward: LaunchForward,
    files: &[PathBuf],
    read_only: bool,
) -> bool {
    if forward_to_running_instance(forward, files, read_only) {
        return true;
    }
    if forward == LaunchForward::Start
        || !fulgur::state::WindowsState::is_session_owned_by_another_process()
    {
        return false;
    }
    log::info!("Another Fulgur process owns the session, waiting for its listener");
    let deadline = Instant::now() + RUNNING_INSTANCE_STARTUP_GRACE;
    while Instant::now() < deadline {
        std::thread::sleep(HAND_OVER_RETRY_INTERVAL);
        if forward_to_running_instance(forward, files, read_only) {
            return true;
        }
    }
    log::warn!("The Fulgur process owning the session never answered, starting normally");
    false
}

/// Hand a launch to the running instance, if there is one.
///
/// ### Arguments
/// - `forward`: What to hand over, from `launch_forward`
/// - `files`: The command-line files, sent for `LaunchForward::Files`
/// - `read_only`: Whether the running instance must open `files` read-only
///
/// ### Returns
/// - `true`: The running instance received the launch, this process must exit
/// - `false`: No instance received it, this process must start normally
#[cfg(any(windows, unix))]
fn forward_to_running_instance(forward: LaunchForward, files: &[PathBuf], read_only: bool) -> bool {
    use fulgur::utils::single_instance::{
        try_forward_to_existing_instance, try_send_command_to_existing_instance,
    };
    match forward {
        LaunchForward::NewTab => try_send_command_to_existing_instance("new-tab"),
        LaunchForward::NewWindow => try_send_command_to_existing_instance("new-window"),
        LaunchForward::Focus => try_send_command_to_existing_instance("focus"),
        LaunchForward::Files => try_forward_to_existing_instance(files, read_only),
        LaunchForward::Start => false,
    }
}

/// Hand a launch to the running instance, if there is one.
///
/// ### Arguments
/// - `_forward`: What to hand over, always `LaunchForward::Start` here
/// - `_files`: The command-line files
/// - `_read_only`: Whether the files were requested read-only
///
/// ### Returns
/// - `false`: This process must start normally
#[cfg(not(any(windows, unix)))]
fn forward_to_running_instance(
    _forward: LaunchForward,
    _files: &[PathBuf],
    _read_only: bool,
) -> bool {
    false
}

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
    // that would restore the same session.
    let forward = launch_forward(std::env::consts::OS, &args, !cli_file_paths.is_empty());
    if hand_over_to_running_instance(forward, &cli_file_paths, read_only) {
        return;
    }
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
        // preview images; this one also serves `file://` URLs for local images.
        match crate::fulgur::utils::http::FileAwareHttpClient::new() {
            Ok(client) => cx.set_http_client(std::sync::Arc::new(client)),
            Err(e) => log::error!("Failed to initialize HTTP client for image loading: {e}"),
        }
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
        let (windows_state, state_db) = match fulgur::state::WindowsState::load_with_db() {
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
                fulgur::shared_state::AppNotification::foreground(NotificationType::Error, problem),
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

/// Report a window that could not be opened, to the log and to the user
///
/// ### Arguments
/// - `window_index`: The index of the window that failed to open.
/// - `restoring`: Whether the window was being restored from the saved session.
/// - `error`: The failure returned by `create_window`.
/// - `cx`: The application context, used to queue the user notification.
fn report_window_creation_failure(
    window_index: usize,
    restoring: bool,
    error: &anyhow::Error,
    cx: &mut gpui_kit::AsyncApp,
) {
    let message = if restoring {
        log::error!("Failed to restore window {window_index}: {error}");
        format!(
            "Window {} could not be restored, its tabs are lost: {error}",
            window_index + 1
        )
    } else {
        log::error!("Failed to create the initial window: {error}");
        format!("The window could not be opened: {error}")
    };
    cx.update(|cx| {
        cx.global::<fulgur::shared_state::SharedAppState>().notify(
            fulgur::shared_state::AppNotification::background(NotificationType::Error, message),
        );
    });
}

/// Create a new window, then deliver the files queued from outside the app
///
/// ### Arguments
/// - `cx`: The application context
/// - `window_index`: The index of the window to create, and of the saved state it restores
/// - `saved_bounds`: Previously loaded window bounds for this window, if any
///
/// ### Errors
/// - Returns an `anyhow::Error` if the window cannot be opened or activated.
///
/// ### Returns
/// - `Ok(())`: The window is open and the queued files were handed to a window
/// - `Err(E)`: The window could not be opened or activated
async fn create_window(
    cx: &mut gpui_kit::AsyncApp,
    window_index: usize,
    saved_bounds: Option<&fulgur::state::SerializedWindowBounds>,
) -> anyhow::Result<()> {
    let (window_bounds, display_id) = match saved_bounds {
        Some(saved) => {
            let (bounds, display_id) = cx.update(|cx| saved.restore_placement(cx));
            (Some(bounds), display_id)
        }
        None => (None, None),
    };
    let window_options = gpui_kit::WindowOptions {
        window_bounds,
        display_id,
        #[cfg(target_os = "linux")]
        app_id: Some(fulgur::utils::portable::window_app_id().to_string()),
        #[cfg(target_os = "linux")]
        window_decorations: Some(gpui_kit::WindowDecorations::Client),
        ..gpui_kit::component::TitleBar::window_options()
    };
    let window = cx
        .open_window(window_options, move |window, cx| {
            fulgur::window_manager::mount_fulgur_window(
                window,
                cx,
                fulgur::WindowInit::Restore(window_index),
                |_, _| {},
            )
            .1
        })
        .await?;
    window.update(cx, |_, window, _| {
        window.activate_window();
    })?;
    // Files can only open once the window's `Root` is mounted: a file that is already
    // open with unsaved changes prompts through a dialog, which the `Root` hosts.
    cx.update(fulgur::Fulgur::deliver_external_open_requests);
    Ok(())
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::{
        Assets, LaunchForward, has_url_scheme, is_launcher_flag, is_read_only_requested,
        launch_forward, url_to_path,
    };
    use gpui_kit::AssetSource;
    use gpui_kit::component::{IconName, IconNamed};
    use std::{
        ffi::{OsStr, OsString},
        os::unix::ffi::OsStrExt,
    };
    use tempfile::TempDir;

    #[test]
    fn password_toggle_icons_are_embedded() {
        for icon in [IconName::Eye, IconName::EyeOff] {
            let path = icon.path();
            assert!(
                Assets.load(&path).expect("load icon").is_some(),
                "{path} is missing from assets/icons"
            );
        }
    }

    /// Build a command line from string slices.
    ///
    /// ### Arguments
    /// - `args`: The arguments, starting with the program name
    ///
    /// ### Returns
    /// - `Vec<OsString>`: The owned command line
    fn command_line(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect()
    }

    #[test]
    fn test_windows_launch_without_files_focuses_the_running_instance() {
        let args = command_line(&["fulgur"]);

        assert_eq!(
            launch_forward("windows", &args, false),
            LaunchForward::Focus
        );
        assert_eq!(
            launch_forward("windows", &command_line(&["fulgur", "--read-only"]), false),
            LaunchForward::Focus
        );
    }

    #[test]
    fn test_windows_launch_forwards_jump_list_tasks_before_files() {
        let new_tab = command_line(&["fulgur", "--new-tab"]);
        let new_window = command_line(&["fulgur", "--new-window", "a.txt"]);

        assert_eq!(
            launch_forward("windows", &new_tab, false),
            LaunchForward::NewTab
        );
        assert_eq!(
            launch_forward("windows", &new_window, true),
            LaunchForward::NewWindow
        );
    }

    #[test]
    fn test_windows_and_linux_launches_forward_files() {
        let args = command_line(&["fulgur", "a.txt"]);

        assert_eq!(launch_forward("windows", &args, true), LaunchForward::Files);
        assert_eq!(launch_forward("linux", &args, true), LaunchForward::Files);
    }

    #[test]
    fn test_linux_launch_focuses_and_ignores_jump_list_flags() {
        assert_eq!(
            launch_forward("linux", &command_line(&["fulgur"]), false),
            LaunchForward::Focus
        );
        assert_eq!(
            launch_forward("linux", &command_line(&["fulgur", "--new-tab"]), false),
            LaunchForward::Focus
        );
    }

    #[test]
    fn test_macos_launch_forwards_files_or_focuses_and_ignores_jump_list_flags() {
        let with_file = command_line(&["fulgur", "--new-tab", "a.txt"]);

        assert_eq!(
            launch_forward("macos", &with_file, true),
            LaunchForward::Files
        );
        assert_eq!(
            launch_forward("macos", &command_line(&["fulgur", "--new-window"]), false),
            LaunchForward::Focus
        );
    }

    #[test]
    fn test_unsupported_platform_launch_always_starts() {
        let args = command_line(&["fulgur", "a.txt"]);

        assert_eq!(launch_forward("freebsd", &args, true), LaunchForward::Start);
        assert_eq!(
            launch_forward("freebsd", &command_line(&["fulgur"]), false),
            LaunchForward::Start
        );
    }

    #[test]
    fn test_jump_list_flag_as_program_name_is_ignored() {
        let args = command_line(&["--new-tab"]);

        assert_eq!(
            launch_forward("windows", &args, false),
            LaunchForward::Focus
        );
    }

    #[test]
    fn test_read_only_flag_is_detected_anywhere_after_the_program_name() {
        assert!(is_read_only_requested(&command_line(&[
            "fulgur",
            "--read-only",
            "a.txt"
        ])));
        assert!(is_read_only_requested(&command_line(&[
            "fulgur",
            "a.txt",
            "--read-only"
        ])));
    }

    #[test]
    fn test_read_only_flag_is_not_detected_when_absent_or_as_the_program_name() {
        assert!(!is_read_only_requested(&command_line(&["fulgur", "a.txt"])));
        assert!(!is_read_only_requested(&command_line(&["--read-only"])));
    }

    #[test]
    fn test_launcher_flags_are_not_file_paths() {
        assert!(is_launcher_flag(OsStr::new("--read-only")));
        assert!(is_launcher_flag(OsStr::new("--new-tab")));
        assert!(is_launcher_flag(OsStr::new("--new-window")));
        assert!(!is_launcher_flag(OsStr::new("a.txt")));
    }

    #[test]
    fn test_non_utf8_arguments_are_file_paths_and_keep_flags_detected() {
        let non_utf8 = OsStr::from_bytes(b"caf\xe9.txt");
        let args = vec![
            OsString::from("fulgur"),
            non_utf8.to_os_string(),
            OsString::from("--read-only"),
        ];

        assert!(!is_launcher_flag(non_utf8));
        assert!(is_read_only_requested(&args));
        assert_eq!(launch_forward("linux", &args, true), LaunchForward::Files);
    }

    #[test]
    fn test_url_to_path_returns_file_for_existing_file_url() {
        let dir = TempDir::new().expect("failed to create temp dir");
        let file_path = dir.path().join("hello world.txt");
        std::fs::write(&file_path, "content").expect("failed to write temp file");

        let path_string = file_path.to_string_lossy();
        let encoded = urlencoding::encode(&path_string);
        let file_url = format!("file://{encoded}");

        let resolved = url_to_path(&file_url);
        assert!(
            resolved.is_some(),
            "existing file URL should resolve to a local path"
        );
    }

    #[test]
    fn test_url_to_path_accepts_bare_absolute_path() {
        let dir = TempDir::new().expect("failed to create temp dir");
        let file_path = dir.path().join("plain.txt");
        std::fs::write(&file_path, "content").expect("failed to write temp file");

        let resolved = url_to_path(&file_path.to_string_lossy());
        assert!(
            resolved.is_some(),
            "a bare absolute path should resolve without a file:// prefix"
        );
    }

    #[test]
    fn test_url_to_path_rejects_invalid_percent_encoded_url() {
        let invalid = "file://%E0%A4%A";
        assert!(
            url_to_path(invalid).is_none(),
            "invalid percent-encoded URL must be rejected"
        );
    }

    #[test]
    fn test_url_to_path_rejects_non_existing_target() {
        let missing_url = "file:///this/path/does/not/exist.txt";
        assert!(
            url_to_path(missing_url).is_none(),
            "non-existing targets must not be returned as openable file paths"
        );
    }

    #[test]
    fn test_url_to_path_rejects_non_file_scheme() {
        assert!(
            url_to_path("http://example.com/etc/passwd").is_none(),
            "non-file URL schemes must be rejected"
        );
        assert!(
            url_to_path("javascript:alert(1)").is_none(),
            "opaque non-file schemes must be rejected"
        );
    }

    #[test]
    fn test_url_to_path_rejects_relative_path() {
        assert!(
            url_to_path("../sensitive").is_none(),
            "relative paths must be rejected so they cannot resolve against cwd"
        );
    }

    #[test]
    fn test_has_url_scheme_classification() {
        assert!(has_url_scheme("http://example.com"));
        assert!(has_url_scheme("file:///tmp/x"));
        assert!(has_url_scheme("mailto:a@b.com"));
        assert!(!has_url_scheme("/Users/me/file.txt"));
        assert!(!has_url_scheme("C:/Users/me/file.txt"));
        assert!(!has_url_scheme("../relative"));
        assert!(!has_url_scheme("/tmp/a:b"));
    }
}
