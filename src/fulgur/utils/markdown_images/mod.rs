//! Resolve Markdown preview images and require permission for remote content.

mod image_source;

pub use image_source::preview_image_source;

#[cfg(test)]
mod test_helpers {
    use crate::fulgur::utils::http::loadable_file_url;
    use gpui_kit::http_client::Url;
    use std::path::PathBuf;

    pub(super) fn base() -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(r"C:\docs")
        } else {
            PathBuf::from("/docs")
        }
    }

    pub(super) fn expected_url(relative: &str) -> String {
        loadable_file_url(Url::from_file_path(base().join(relative)).unwrap())
    }
}
