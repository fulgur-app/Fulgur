mod defaults;
mod dispatch;

use defaults::default_keybinding_dispatch_specs;
use dispatch::KeybindingDispatchSpec;
use gpui_kit::KeyBinding;

/// Key context set on the application content element, used to scope keybindings.
pub const KEY_CONTEXT_FULGUR: &str = "Fulgur";

/// Key context the editor binds its own actions under.
pub const KEY_CONTEXT_INPUT: &str = "Input";

/// Key context set on the URL combo box of the Open Remote File dialog.
pub const KEY_CONTEXT_REMOTE_URL_COMBO: &str = "RemoteUrlCombo";

/// Key context set on the local and remote path browsers of the open dialogs.
pub const KEY_CONTEXT_PATH_BROWSER: &str = "PathBrowser";

/// Context predicate for keybindings scoped to the application content.
const SCOPED_BINDING_PREDICATE: &str = "Fulgur || (Fulgur > Input)";

/// Context predicate for the URL combo box binding, as deep as the bindings of its input.
const REMOTE_URL_COMBO_BINDING_PREDICATE: &str = "RemoteUrlCombo || (RemoteUrlCombo > Input)";

/// Context predicate for the path browser binding, as deep as the bindings of its input.
const PATH_BROWSER_BINDING_PREDICATE: &str = "PathBrowser || (PathBrowser > Input)";

/// Build the default runtime keybindings for the application.
///
/// ### Returns:
/// - `Vec<KeyBinding>`: The platform-specific list of GPUI keybindings.
pub fn build_default_key_bindings() -> Vec<KeyBinding> {
    default_keybinding_dispatch_specs()
        .into_iter()
        .map(KeybindingDispatchSpec::into_key_binding)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{build_default_key_bindings, default_keybinding_dispatch_specs};
    use core::prelude::v1::test;

    #[test]
    fn test_build_default_key_bindings_matches_dispatch_spec_count() {
        let specs = default_keybinding_dispatch_specs();
        let keybindings = build_default_key_bindings();
        assert_eq!(keybindings.len(), specs.len());
    }
}
