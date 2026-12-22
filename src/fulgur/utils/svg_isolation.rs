//! Keep untrusted SVG images from reading local files.

use base64::{Engine, engine::general_purpose::STANDARD as BASE64};

const WRAPPER_START: &str =
    r#"<svg xmlns="http://www.w3.org/2000/svg"><image href="data:image/svg+xml;base64,"#;
const WRAPPER_END: &str = r#""/></svg>"#;

/// Embed an untrusted SVG in a trusted one, so rendering it opens no file.
///
/// ### Arguments
/// - `svg`: The untrusted SVG, plain or gzip-compressed.
///
/// ### Returns
/// - `Vec<u8>`: An SVG that renders like `svg`, without its external images.
#[must_use]
pub fn isolate_svg(svg: &[u8]) -> Vec<u8> {
    let mut wrapped = String::from(WRAPPER_START);
    BASE64.encode_string(svg, &mut wrapped);
    wrapped.push_str(WRAPPER_END);
    wrapped.into_bytes()
}

/// Isolate image bytes that the GPUI image loader would render as an SVG.
///
/// ### Arguments
/// - `bytes`: The untrusted image file.
///
/// ### Returns
/// - `Vec<u8>`: The bytes unchanged for a raster image, otherwise wrapped by
///   [`isolate_svg`].
#[must_use]
pub fn isolate_unless_raster(bytes: Vec<u8>) -> Vec<u8> {
    if image::guess_format(&bytes).is_ok() {
        bytes
    } else {
        isolate_svg(&bytes)
    }
}

#[cfg(test)]
pub(crate) mod test_helpers {
    use gpui_kit::{RenderImage, SvgRenderer};
    use std::path::Path;
    use std::sync::Arc;

    /// Render SVG bytes with GPUI's own renderer, as the image loader does.
    pub(crate) fn render(svg: &[u8]) -> Arc<RenderImage> {
        SvgRenderer::new(Arc::new(()))
            .render_single_frame(svg, 1.0)
            .expect("expected the SVG to render")
    }

    /// Return whether an SVG renders to fully transparent pixels.
    pub(crate) fn renders_blank(svg: &[u8]) -> bool {
        render(svg)
            .as_bytes(0)
            .expect("expected a frame")
            .iter()
            .all(|byte| *byte == 0)
    }

    /// Write an opaque image in `dir` and return an SVG that references it.
    pub(crate) fn svg_reading_a_local_file(dir: &Path) -> String {
        let secret = dir.join("secret.svg");
        std::fs::write(
            &secret,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="red"/></svg>"#,
        )
        .expect("write the referenced image");
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><image width="8" height="8" href="{}"/></svg>"#,
            secret.display()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::test_helpers::{render, renders_blank, svg_reading_a_local_file};
    use super::{isolate_svg, isolate_unless_raster};
    use flate2::Compression;
    use flate2::write::GzEncoder;
    use std::io::Write as _;

    /// The unprotected render is the control: if it turns blank, GPUI no longer
    /// opens referenced files and the isolation can go.
    fn assert_isolation_blocks_the_read(svg: &[u8]) {
        assert!(!renders_blank(svg), "the reference should be readable");
        assert!(renders_blank(&isolate_svg(svg)), "a local file was read");
    }

    #[test]
    fn isolated_svg_does_not_read_a_referenced_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert_isolation_blocks_the_read(svg_reading_a_local_file(dir.path()).as_bytes());
    }

    #[test]
    fn isolated_svg_does_not_read_a_file_referenced_by_a_filter() {
        let dir = tempfile::tempdir().expect("temp dir");
        let svg = svg_reading_a_local_file(dir.path())
            .replace(
                "<image width=\"8\" height=\"8\"",
                "<filter id=\"f\"><feImage",
            )
            .replace(
                "/></svg>",
                "/></filter><rect width=\"8\" height=\"8\" filter=\"url(#f)\"/></svg>",
            );
        assert_isolation_blocks_the_read(svg.as_bytes());
    }

    #[test]
    fn isolated_compressed_svg_does_not_read_a_referenced_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
        encoder
            .write_all(svg_reading_a_local_file(dir.path()).as_bytes())
            .expect("compress");
        assert_isolation_blocks_the_read(&encoder.finish().expect("compress"));
    }

    #[test]
    fn isolated_svg_does_not_read_a_file_referenced_by_a_deeper_svg() {
        let dir = tempfile::tempdir().expect("temp dir");
        let nested = isolate_svg(svg_reading_a_local_file(dir.path()).as_bytes());
        assert!(renders_blank(&isolate_svg(&nested)));
    }

    #[test]
    fn isolated_svg_keeps_its_size_and_pixels() {
        for attributes in [
            r#"width="40" height="20""#,
            r#"viewBox="0 0 40 20""#,
            r#"width="80" height="60" viewBox="0 0 40 20""#,
            r#"width="300" height="150""#,
        ] {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" {attributes}><rect x="2" y="3" width="30" height="12" rx="4" fill="#38c" opacity="0.6"/><text x="4" y="14" font-size="10">Hi</text></svg>"##
            );
            let direct = render(svg.as_bytes());
            let isolated = render(&isolate_svg(svg.as_bytes()));
            assert_eq!(isolated.size(0), direct.size(0), "{attributes}");
            assert!(
                isolated.as_bytes(0) == direct.as_bytes(0),
                "pixels differ for {attributes}"
            );
        }
    }

    #[test]
    fn only_raster_images_are_left_unwrapped() {
        for raster in [b"\x89PNG\r\n\x1a\n".as_slice(), b"GIF89a", b"\xff\xd8\xff"] {
            assert_eq!(isolate_unless_raster(raster.to_vec()), raster);
        }
        for other in [b"<svg/>".as_slice(), b"\x1f\x8b\x08", b" \n<?xml ?>", b""] {
            assert_eq!(isolate_unless_raster(other.to_vec()), isolate_svg(other));
        }
    }
}
