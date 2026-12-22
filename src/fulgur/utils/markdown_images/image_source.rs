use crate::fulgur::utils::http::{is_network_or_verbatim_path, loadable_file_url};
use crate::fulgur::utils::markdown_links::resolve_local_path;
use crate::fulgur::utils::svg_isolation::isolate_svg;
use data_url::DataUrl;
use gpui_kit::http_client::Url;
use gpui_kit::{Image, ImageFormat, ImageSource, SharedUri};
use std::path::Path;
use std::sync::{Arc, LazyLock};

/// An embedded placeholder that cannot trigger filesystem or network access.
static BLOCKED_IMAGE: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        br##"<svg xmlns="http://www.w3.org/2000/svg" width="180" height="24"><rect width="180" height="24" rx="4" fill="#eee"/><text x="8" y="16" font-size="12" fill="#555">Remote image blocked</text></svg>"##.to_vec(),
    ))
});

/// Resolve a preview image without fetching remote content unless opted in.
///
/// ### Arguments
/// - `uri`: The image URL as written in the document.
/// - `base_dir`: The directory of the previewed file, used to resolve
///   relative paths; `None` leaves them unresolved.
/// - `load_remote_images`: Whether the user has enabled HTTP and HTTPS images.
///
/// ### Returns
/// - `ImageSource`: A local or permitted remote URI, decoded embedded image,
///   or an embedded placeholder for blocked or unsupported URIs.
#[must_use]
pub fn preview_image_source(
    uri: &SharedUri,
    base_dir: Option<&Path>,
    load_remote_images: bool,
) -> ImageSource {
    if let Some(file_url) = local_path_to_file_url(uri, base_dir) {
        return SharedUri::from(file_url).into();
    }
    if let Ok(data) = DataUrl::process(uri)
        && let Some(format) = ImageFormat::from_mime_type(&format!(
            "{}/{}",
            data.mime_type().type_,
            data.mime_type().subtype
        ))
        && let Ok((bytes, _fragment)) = data.decode_to_vec()
    {
        let bytes = if format == ImageFormat::Svg {
            isolate_svg(&bytes)
        } else {
            bytes
        };
        return ImageSource::Image(Arc::new(Image::from_bytes(format, bytes)));
    }
    if let Ok(url) = Url::parse(uri) {
        if url.scheme() == "file" {
            return SharedUri::from(loadable_file_url(url)).into();
        }
        if load_remote_images && matches!(url.scheme(), "http" | "https") {
            return uri.clone().into();
        }
    }
    ImageSource::Image(Arc::clone(&BLOCKED_IMAGE))
}

/// Convert a local image path to an absolute `file://localhost/` URL.
///
/// ### Arguments
/// - `url`: The raw image URL from the document, possibly percent-encoded and
///   carrying a query or fragment.
/// - `base_dir`: The directory used to resolve a relative path.
///
/// ### Returns
/// - `Some(String)`: A `file://localhost/` URL for a resolvable local path.
/// - `None`: The URL is remote, already a URL, a network or verbatim path, or a
///   relative path that cannot be resolved without a base directory.
fn local_path_to_file_url(url: &str, base_dir: Option<&Path>) -> Option<String> {
    let trimmed = url.trim();
    if trimmed.is_empty() || is_non_local_reference(trimmed) {
        return None;
    }

    let absolute = resolve_local_path(trimmed, base_dir)?;
    if is_network_or_verbatim_path(&absolute) {
        return None;
    }

    Url::from_file_path(&absolute).ok().map(loadable_file_url)
}

/// Return whether a reference should be left untouched (not a local path).
///
/// ### Arguments
/// - `reference`: The trimmed URL to classify.
///
/// ### Returns
/// - `true`: The reference is remote, a data URI, protocol-relative, or an
///   existing `file://` URL.
/// - `false`: The reference is a local filesystem path.
fn is_non_local_reference(reference: &str) -> bool {
    const NON_LOCAL_PREFIXES: [&str; 5] = ["http://", "https://", "file://", "data:", "//"];
    NON_LOCAL_PREFIXES.iter().any(|prefix| {
        reference
            .get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
    })
}

#[cfg(test)]
mod tests {
    use super::super::test_helpers::{base, expected_url};
    use super::{BLOCKED_IMAGE, preview_image_source};
    use crate::fulgur::utils::svg_isolation::{
        isolate_svg,
        test_helpers::{renders_blank, svg_reading_a_local_file},
    };
    use gpui_kit::base::text::editor_host::{BlockNode, InlineNode, parse_markdown};
    use gpui_kit::{ImageSource, Resource, SharedUri};
    use std::path::Path;
    use std::sync::Arc;

    /// Resolve `uri` and return the URI it is loaded from.
    fn loaded_uri(uri: &str, base_dir: Option<&Path>) -> Option<String> {
        match preview_image_source(&SharedUri::from(uri.to_string()), base_dir, false) {
            ImageSource::Resource(Resource::Uri(url)) => Some(url.to_string()),
            _ => None,
        }
    }

    /// Parse `source` as the preview does and resolve every image it holds.
    fn loaded_document_uris(source: &str) -> Vec<Option<String>> {
        parse_markdown(source, Arc::default())
            .expect("expected Markdown to parse")
            .iter()
            .filter_map(|block| match block {
                BlockNode::Paragraph(paragraph) => Some(paragraph),
                _ => None,
            })
            .flat_map(|paragraph| paragraph.children().iter().filter_map(InlineNode::as_image))
            .map(|image| loaded_uri(&image.url, Some(&base())))
            .collect()
    }

    #[test]
    fn resolves_relative_image_against_the_base_dir() {
        assert_eq!(
            loaded_uri("img/logo.png", Some(&base())),
            Some(expected_url("img/logo.png"))
        );
    }

    #[test]
    fn decodes_percent_encoded_image_path() {
        assert_eq!(
            loaded_uri("my%20image.png", Some(&base())),
            Some(expected_url("my image.png"))
        );
        assert_eq!(
            loaded_uri("caf%C3%A9.png", Some(&base())),
            Some(expected_url("café.png"))
        );
    }

    #[test]
    fn drops_query_and_fragment_from_local_image() {
        assert_eq!(
            loaded_uri("logo.png?v=2#top", Some(&base())),
            Some(expected_url("logo.png"))
        );
    }

    #[test]
    fn resolves_absolute_image_without_base_dir() {
        let absolute = base().join("my%20image.png");
        assert_eq!(
            loaded_uri(&absolute.display().to_string(), None),
            Some(expected_url("my image.png"))
        );
    }

    #[test]
    fn relative_image_without_base_dir_is_blocked() {
        assert_eq!(loaded_uri("logo.png", None), None);
    }

    #[cfg(windows)]
    #[test]
    fn unc_image_is_blocked() {
        assert_eq!(loaded_uri(r"\\attacker\share\x.png", Some(&base())), None);
    }

    #[cfg(windows)]
    #[test]
    fn relative_image_resolves_against_canonical_verbatim_base() {
        let dir = tempfile::tempdir().expect("temp dir");
        let canonical = std::fs::canonicalize(dir.path()).expect("canonicalize temp dir");
        assert!(canonical.to_string_lossy().starts_with(r"\\?\"));
        let loaded = loaded_uri("img/logo.png", Some(&canonical)).expect("relative image loads");
        assert!(loaded.starts_with("file://localhost/"), "{loaded}");
        assert!(loaded.ends_with("/img/logo.png"), "{loaded}");
    }

    #[test]
    fn document_images_with_escaped_alt_or_quoted_title_resolve() {
        let source = "![a\\]b](a.png) ![t](b.png \"say \\\"hi\\\"\") ![t](<c d.png> 'x')";
        assert_eq!(
            loaded_document_uris(source),
            [
                Some(expected_url("a.png")),
                Some(expected_url("b.png")),
                Some(expected_url("c d.png")),
            ]
        );
    }

    #[test]
    fn document_reference_images_resolve() {
        let source =
            "![logo][ref] and ![Logo]\n\n[ref]: img/logo.png \"Logo\"\n[logo]: <my logo.png>\n";
        assert_eq!(
            loaded_document_uris(source),
            [
                Some(expected_url("img/logo.png")),
                Some(expected_url("my logo.png")),
            ]
        );
    }

    #[test]
    fn document_html_images_resolve_their_src_only() {
        let source = "Inline <img data-src=\"lazy.png\" src=\"real.png\"> image.";
        assert_eq!(
            loaded_document_uris(source),
            [Some(expected_url("real.png"))]
        );
    }

    #[test]
    fn preview_blocks_remote_and_unsupported_image_sources_by_default() {
        for uri in [
            "https://example.com/pixel.png",
            "http://localhost/admin",
            "http://127.0.0.1/pixel.png",
            "http://192.168.1.1/pixel.png",
            "http://10.0.0.1/pixel.png",
            "http://172.16.0.1/pixel.png",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/pixel.png",
            "HTTP://LOCALHOST/pixel.png",
            "//example.com/pixel.png",
            "ftp://example.com/pixel.png",
        ] {
            let ImageSource::Image(image) = preview_image_source(&uri.into(), Some(&base()), false)
            else {
                panic!("expected a non-network placeholder for {uri}");
            };
            assert!(Arc::ptr_eq(&image, &BLOCKED_IMAGE), "{uri}");
        }
    }

    #[test]
    fn preview_remote_images_require_explicit_opt_in() {
        for uri in ["http://localhost/a.png", "https://example.com/a.png"] {
            assert!(matches!(
                preview_image_source(&uri.into(), Some(&base()), true),
                ImageSource::Resource(Resource::Uri(url)) if url.as_ref() == uri
            ));
        }
    }

    #[test]
    fn preview_keeps_local_images_uri_backed() {
        let uri = expected_url("image.png");
        for enabled in [false, true] {
            assert!(matches!(
                preview_image_source(&uri.clone().into(), None, enabled),
                ImageSource::Resource(Resource::Uri(url)) if url.as_ref() == uri
            ));
        }
    }

    #[test]
    fn preview_decodes_embedded_images_without_remote_permission() {
        for (uri, expected) in [
            (
                "data:image/png;base64,iVBORw0KGgo=",
                b"\x89PNG\r\n\x1a\n".to_vec(),
            ),
            (
                "data:image/svg+xml,%3Csvg%3E%3C/svg%3E",
                isolate_svg(b"<svg></svg>"),
            ),
        ] {
            let ImageSource::Image(image) = preview_image_source(&uri.into(), Some(&base()), false)
            else {
                panic!("expected an embedded image for {uri}");
            };
            assert_eq!(image.bytes(), expected);
        }
    }

    #[test]
    fn embedded_svg_does_not_read_a_referenced_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let svg = svg_reading_a_local_file(dir.path());
        assert!(!renders_blank(svg.as_bytes()));
        let uri = format!("data:image/svg+xml,{}", urlencoding::encode(&svg));
        let ImageSource::Image(image) = preview_image_source(&uri.into(), Some(&base()), false)
        else {
            panic!("expected an embedded image");
        };
        assert!(renders_blank(image.bytes()));
    }
}
