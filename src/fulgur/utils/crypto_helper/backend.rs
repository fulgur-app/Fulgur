use parking_lot::Mutex;
use std::{
    collections::HashMap,
    ffi::OsStr,
    path::Path,
    sync::{
        Once, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

use super::SERVICE_NAME;

/// Registers the platform credential store as the `keyring-core` default.
///
/// ### Errors
/// - Returns an error if the platform store cannot be created or the current
///   platform has no supported native store.
///
/// ### Returns
/// - `Ok(())`: The default store was registered.
/// - `Err(anyhow::Error)`: The store could not be created or is unsupported.
#[cfg(target_os = "macos")]
fn register_platform_store() -> anyhow::Result<()> {
    let store = apple_native_keyring_store::keychain::Store::new()
        .map_err(|e| anyhow::anyhow!("Failed to create macOS keychain store: {e}"))?;
    keyring_core::set_default_store(store);
    Ok(())
}

/// See the macOS variant of [`register_platform_store`].
#[cfg(target_os = "windows")]
fn register_platform_store() -> anyhow::Result<()> {
    let store = windows_native_keyring_store::Store::new()
        .map_err(|e| anyhow::anyhow!("Failed to create Windows credential store: {e}"))?;
    keyring_core::set_default_store(store);
    Ok(())
}

/// See the macOS variant of [`register_platform_store`].
#[cfg(target_os = "linux")]
fn register_platform_store() -> anyhow::Result<()> {
    let store = dbus_secret_service_keyring_store::store::Store::new()
        .map_err(|e| anyhow::anyhow!("Failed to create Linux Secret Service store: {e}"))?;
    keyring_core::set_default_store(store);
    Ok(())
}

/// See the macOS variant of [`register_platform_store`].
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn register_platform_store() -> anyhow::Result<()> {
    Err(anyhow::anyhow!(
        "No native keychain backend is available for this platform"
    ))
}

/// Ensures the platform credential store is registered exactly once.
///
/// ### Errors
/// - Returns an error if the platform store could not be registered.
///
/// ### Returns
/// - `Ok(())`: The default store is registered and ready.
/// - `Err(anyhow::Error)`: The default store could not be registered.
pub fn init_keychain_backend() -> anyhow::Result<()> {
    static STORE_INIT: Once = Once::new();
    static INIT_OK: AtomicBool = AtomicBool::new(false);
    STORE_INIT.call_once(|| match register_platform_store() {
        Ok(()) => INIT_OK.store(true, Ordering::SeqCst),
        Err(e) => log::error!("Failed to register keychain backend: {e}"),
    });
    if INIT_OK.load(Ordering::SeqCst) {
        Ok(())
    } else {
        Err(anyhow::anyhow!("Keychain backend is not available"))
    }
}

/// Checks whether an environment variable contains a truthy value.
///
/// Accepted truthy values are: `1`, `true`, `yes`, `on` (case-insensitive).
///
/// ### Arguments
/// - `name`: The environment variable name to evaluate.
///
/// ### Returns
/// - `true`: If the variable exists and is set to a recognized truthy value.
/// - `false`: Otherwise.
fn env_var_is_truthy(name: &str) -> bool {
    matches!(
        std::env::var(name)
            .ok()
            .map(|v| v.to_ascii_lowercase())
            .as_deref(),
        Some("1" | "true" | "yes" | "on")
    )
}

/// Inputs of the keychain backend decision, read once from the process environment.
#[derive(Debug, Clone, Copy, Default)]
struct KeychainEnvironment {
    force_real: bool,      //`FULGUR_USE_REAL_KEYCHAIN` is truthy
    force_in_memory: bool, //`FULGUR_DISABLE_KEYCHAIN` is truthy
    ci: bool,              //`CI` is truthy
    test_binary: bool,     //Running as a `cargo test` binary of this crate
    debug_build: bool,     //Compiled with `debug_assertions`
}

impl KeychainEnvironment {
    /// Reads the keychain backend inputs from the current process.
    ///
    /// ### Returns
    /// - `KeychainEnvironment`: The snapshot of env vars and build/test flags.
    fn current() -> Self {
        Self {
            force_real: env_var_is_truthy("FULGUR_USE_REAL_KEYCHAIN"),
            force_in_memory: env_var_is_truthy("FULGUR_DISABLE_KEYCHAIN"),
            ci: env_var_is_truthy("CI"),
            test_binary: cfg!(test)
                || std::env::current_exe().is_ok_and(|exe| is_cargo_test_binary(&exe)),
            debug_build: cfg!(debug_assertions),
        }
    }
}

/// Why keychain operations were diverted to the in-memory backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InMemoryKeychainReason {
    TestBinary,
    EnvOverride(&'static str),
}

/// Decides whether keychain operations should use the in-memory backend.
///
/// ### Description
/// Precedence:
/// 1. `FULGUR_USE_REAL_KEYCHAIN=1` always forces the real keychain backend.
/// 2. Test binaries (`cfg(test)` or the [`is_cargo_test_binary`] layout) use
///    the in-memory backend, which avoids interactive keychain prompts.
/// 3. `FULGUR_DISABLE_KEYCHAIN=1` forces the in-memory backend.
/// 4. `CI=1` forces the in-memory backend in debug builds only, so a release
///    build launched from a shell exporting `CI` keeps its keys persistent.
///
/// ### Arguments
/// - `env`: The environment snapshot to evaluate.
///
/// ### Returns
/// - `Some(InMemoryKeychainReason)`: Use in-memory storage, for that reason.
/// - `None`: Use the platform keychain backend.
fn in_memory_keychain_reason(env: KeychainEnvironment) -> Option<InMemoryKeychainReason> {
    if env.force_real {
        return None;
    }
    if env.test_binary {
        return Some(InMemoryKeychainReason::TestBinary);
    }
    if env.force_in_memory {
        return Some(InMemoryKeychainReason::EnvOverride(
            "FULGUR_DISABLE_KEYCHAIN",
        ));
    }
    if env.ci && env.debug_build {
        return Some(InMemoryKeychainReason::EnvOverride("CI"));
    }
    None
}

/// Determines whether keychain operations should use the in-memory backend.
///
/// ### Returns
/// - `true`: Use in-memory keychain storage.
/// - `false`: Use the platform keychain backend.
pub(super) fn should_use_in_memory_keychain() -> bool {
    match in_memory_keychain_reason(KeychainEnvironment::current()) {
        Some(InMemoryKeychainReason::EnvOverride(variable)) => {
            static WARN_ONCE: Once = Once::new();
            WARN_ONCE.call_once(|| {
                log::warn!(
                    "Keychain disabled by the {variable} environment variable: private keys and \
                     device API keys are kept in memory only and will be lost on exit. \
                     Set FULGUR_USE_REAL_KEYCHAIN=1 to use the system keychain."
                );
            });
            true
        }
        Some(InMemoryKeychainReason::TestBinary) => true,
        None => false,
    }
}

/// Checks whether an executable path looks like a binary emitted by `cargo test`.
///
/// ### Arguments
/// - `exe`: The executable path to inspect.
///
/// ### Returns
/// - `true`: The path matches a `cargo test` binary layout.
/// - `false`: Otherwise.
fn is_cargo_test_binary(exe: &Path) -> bool {
    let has_hashed_test_name = exe
        .file_name()
        .and_then(OsStr::to_str)
        .is_some_and(|name| name.contains('-'));
    let Some(parent) = exe.parent() else {
        return false;
    };
    let in_deps_dir = parent.ends_with("deps");
    let in_build_out_dir = parent.ends_with("out")
        && parent
            .ancestors()
            .nth(3)
            .is_some_and(|build| build.ends_with("build"));
    has_hashed_test_name && (in_deps_dir || in_build_out_dir)
}

/// Returns the process-local in-memory keychain store.
///
/// ### Returns
/// - `&'static Mutex<HashMap<String, String>>`: Shared in-memory credential store.
fn in_memory_keychain() -> &'static Mutex<HashMap<String, String>> {
    static STORE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Builds the in-memory storage key for a keychain user entry.
///
/// ### Arguments
/// - `user`: The keychain entry name (for example, `private_key`).
///
/// ### Returns
/// - `String`: A namespaced key using the service name and user.
fn in_memory_key(user: &str) -> String {
    format!("{SERVICE_NAME}:{user}")
}

/// Saves or removes a value in the in-memory keychain backend.
///
/// ### Arguments
/// - `user`: The keychain entry name.
/// - `value`: The value to save.
pub(super) fn save_or_remove_to_in_memory_keychain(user: &str, value: Option<&str>) {
    let mut keychain = in_memory_keychain().lock();
    let key = in_memory_key(user);
    if let Some(value) = value
        && !value.is_empty()
    {
        keychain.insert(key, value.to_string());
    } else {
        keychain.remove(&key);
    }
}

/// Loads a value from the in-memory keychain backend.
///
/// ### Arguments
/// - `user`: The keychain entry name.
///
/// ### Returns
/// - `Some(String)`: The value exists.
/// - `None`: The value does not exist.
pub(super) fn load_from_in_memory_keychain(user: &str) -> Option<String> {
    let keychain = in_memory_keychain().lock();
    keychain.get(&in_memory_key(user)).cloned()
}

/// Returns the in-memory entries whose reads fail, to simulate a locked keychain.
///
/// ### Returns
/// - `&'static Mutex<HashSet<String>>`: The keychain entry names marked as unreadable.
#[cfg(all(test, feature = "gpui-test-support"))]
fn unreadable_entries() -> &'static Mutex<std::collections::HashSet<String>> {
    static ENTRIES: OnceLock<Mutex<std::collections::HashSet<String>>> = OnceLock::new();
    ENTRIES.get_or_init(Mutex::default)
}

/// Tells whether a test marked an in-memory keychain entry as unreadable.
///
/// ### Arguments
/// - `user`: The keychain entry name.
///
/// ### Returns
/// - `true`: Reading the entry must fail.
/// - `false`: The entry is read normally.
#[cfg(all(test, feature = "gpui-test-support"))]
pub(super) fn is_in_memory_entry_unreadable(user: &str) -> bool {
    unreadable_entries().lock().contains(user)
}

/// Makes reads of one in-memory keychain entry fail, or succeed again. Writes still work.
///
/// ### Arguments
/// - `user`: The keychain entry name.
/// - `unreadable`: Whether reading the entry must fail.
#[cfg(all(test, feature = "gpui-test-support"))]
pub(super) fn set_in_memory_entry_unreadable(user: &str, unreadable: bool) {
    let mut entries = unreadable_entries().lock();
    if unreadable {
        entries.insert(user.to_string());
    } else {
        entries.remove(user);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        InMemoryKeychainReason, KeychainEnvironment, in_memory_keychain_reason,
        is_cargo_test_binary,
    };
    use std::path::Path;

    #[test]
    fn ci_in_a_release_build_keeps_the_platform_keychain() {
        let env = KeychainEnvironment {
            ci: true,
            ..KeychainEnvironment::default()
        };
        assert_eq!(in_memory_keychain_reason(env), None);
    }

    #[test]
    fn ci_in_a_debug_build_uses_the_in_memory_keychain() {
        let env = KeychainEnvironment {
            ci: true,
            debug_build: true,
            ..KeychainEnvironment::default()
        };
        assert_eq!(
            in_memory_keychain_reason(env),
            Some(InMemoryKeychainReason::EnvOverride("CI"))
        );
    }

    #[test]
    fn disable_keychain_applies_to_release_builds() {
        let env = KeychainEnvironment {
            force_in_memory: true,
            ..KeychainEnvironment::default()
        };
        assert_eq!(
            in_memory_keychain_reason(env),
            Some(InMemoryKeychainReason::EnvOverride(
                "FULGUR_DISABLE_KEYCHAIN"
            ))
        );
    }

    #[test]
    fn test_binaries_use_the_in_memory_keychain_without_an_env_override() {
        let env = KeychainEnvironment {
            test_binary: true,
            ci: true,
            debug_build: true,
            ..KeychainEnvironment::default()
        };
        assert_eq!(
            in_memory_keychain_reason(env),
            Some(InMemoryKeychainReason::TestBinary)
        );
    }

    #[test]
    fn use_real_keychain_overrides_every_other_input() {
        let env = KeychainEnvironment {
            force_real: true,
            force_in_memory: true,
            ci: true,
            test_binary: true,
            debug_build: true,
        };
        assert_eq!(in_memory_keychain_reason(env), None);
    }

    #[test]
    fn plain_environment_uses_the_platform_keychain() {
        assert_eq!(
            in_memory_keychain_reason(KeychainEnvironment::default()),
            None
        );
    }

    #[test]
    fn classic_deps_layout_is_a_test_binary() {
        assert!(is_cargo_test_binary(Path::new(
            "target/debug/deps/fulgur-1f83395f87a92e52.exe"
        )));
    }

    #[test]
    fn build_dir_layout_is_a_test_binary() {
        assert!(is_cargo_test_binary(Path::new(
            "target/debug/build/Fulgur/1f83395f87a92e52/out/fulgur-1f83395f87a92e52.exe"
        )));
    }

    #[test]
    fn release_app_binary_is_not_a_test_binary() {
        assert!(!is_cargo_test_binary(Path::new(
            "target/release/Fulgur.exe"
        )));
    }

    #[test]
    fn build_script_out_dir_without_build_ancestor_is_not_a_test_binary() {
        assert!(!is_cargo_test_binary(Path::new(
            "C:/Program Files/out/fulgur-app.exe"
        )));
    }
}
