use crate::fulgur::settings::Settings;
use crate::fulgur::utils::{
    atomic_write::{atomic_write_file, backup_path_for},
    portable::{self, PortableLayout},
};
use std::{fs, path::Path};

impl Settings {
    /// Save the settings to a specific path
    ///
    /// ### Description
    /// Core implementation for saving settings. Can be used with custom paths
    /// for testing or alternative storage locations. Uses atomic file writes to
    /// prevent corruption when multiple windows write simultaneously.
    ///
    /// ### Arguments
    /// - `path`: The path to save the settings to
    ///
    /// ### Errors
    /// Returns an error if serialization to JSON fails or if the atomic write
    /// to the target path fails.
    ///
    /// ### Returns
    /// - `Ok(())`: The result of the operation
    /// - `Err(anyhow::Error)`: If there was an error saving the settings
    pub fn save_to_path(&self, path: &Path) -> anyhow::Result<()> {
        let json = self.to_settings_json(portable::layout())?;
        if path.exists() {
            let backup = backup_path_for(path);
            if let Err(e) = fs::copy(path, &backup) {
                log::warn!(
                    "Failed to back up settings to '{}': {}",
                    backup.display(),
                    e
                );
            }
        }
        atomic_write_file(path, json.as_bytes()).map(|_| ())
    }

    /// Serialize the settings as stored in the settings file
    ///
    /// ### Arguments
    /// - `layout`: The portable layout recent files are persisted relative to, if any
    ///
    /// ### Errors
    /// - Returns an error if serialization to JSON fails.
    ///
    /// ### Returns
    /// - `Ok(String)`: The pretty-printed JSON
    /// - `Err(anyhow::Error)`: The settings could not be serialized
    pub(in crate::fulgur::settings) fn to_settings_json(
        &self,
        layout: Option<&PortableLayout>,
    ) -> anyhow::Result<String> {
        let json = match layout {
            Some(layout) => {
                let mut persisted = self.clone();
                persisted.recent_files = self.recent_files.to_persisted(layout);
                serde_json::to_string_pretty(&persisted)
            }
            None => serde_json::to_string_pretty(self),
        };
        json.map_err(|e| anyhow::anyhow!("Failed to serialize settings: {e}"))
    }

    /// Save the settings to the default state file location
    ///
    /// ### Errors
    /// Returns an error if the settings file path cannot be resolved or if the
    /// underlying write fails.
    ///
    /// ### Returns
    /// - `Ok(())`: The result of the operation
    /// - `Err(anyhow::Error)`: If there was an error saving the settings
    pub fn save(&self) -> anyhow::Result<()> {
        let path = Self::settings_file_path()?;
        self.save_to_path(&path)
    }
}
