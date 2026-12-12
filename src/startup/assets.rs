use gpui_kit::{AssetSource, SharedString};
use rust_embed::RustEmbed;
use std::borrow::Cow;

#[derive(RustEmbed)]
#[folder = "./assets"]
#[include = "icons/**/*.svg"]
#[include = "icon_square.png"]
#[include = "icon.png"]
#[include = "icon.icns"]
#[include = "icon.ico"]
pub(crate) struct Assets;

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

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::Assets;
    use gpui_kit::AssetSource;
    use gpui_kit::component::{IconName, IconNamed};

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
}
