mod load;
mod save;
mod validation;

pub use load::StartupSettings;

use super::Settings;
use std::path::PathBuf;

impl Settings {
    /// Get the path to the settings file
    ///
    /// ### Returns
    /// - `Ok(PathBuf)`: The path to the settings file
    /// - `Err(anyhow::Error)`: If there was an error getting the path
    fn settings_file_path() -> anyhow::Result<PathBuf> {
        let mut path = crate::fulgur::utils::paths::config_dir()?;
        path.push("settings.json");
        Ok(path)
    }

    /// Get the recent files
    ///
    /// ### Returns
    /// - `Vec<PathBuf>`: The recent files
    #[must_use]
    pub fn get_recent_files(&self) -> Vec<PathBuf> {
        let mut files = self.recent_files.get_files().clone();
        files.reverse();
        files
    }

    /// Move a file to the top of the recent files, in memory only
    ///
    /// ### Arguments
    /// - `file`: The file to add
    pub fn add_recent_file(&mut self, file: PathBuf) {
        if self.recent_files.get_files().contains(&file) {
            self.recent_files.remove_file(&file);
        }
        self.recent_files.add_file(file);
    }
}
