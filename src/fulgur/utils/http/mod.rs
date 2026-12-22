//! HTTP client used by the GPUI image loader for Markdown preview images.

use crate::fulgur::utils::http_agent::new_http_agent;
use crate::fulgur::utils::svg_isolation::isolate_unless_raster;
use futures::AsyncReadExt as _;
use futures::channel::oneshot;
use futures::future::BoxFuture;
use gpui_kit::http_client::http::{
    HeaderValue,
    header::{CONTENT_LENGTH, USER_AGENT},
};
use gpui_kit::http_client::{
    AsyncBody, HttpClient, RedirectPolicy, Request, RequestTimeout, Response, StatusCode, Url,
};
use std::fs::File;
use std::io::Read as _;
use std::path::{Component, Path, Prefix};
use std::time::Duration;

/// An [`HttpClient`] that serves `file://localhost/` URLs from the local
/// filesystem and sends every other request through a `ureq` agent.
pub struct FileAwareHttpClient {
    agent: ureq::Agent,
    user_agent: HeaderValue,
}

impl FileAwareHttpClient {
    /// Build a client with a Fulgur user agent.
    ///
    /// ### Returns
    /// - `FileAwareHttpClient`: A ready-to-use client.
    #[must_use]
    pub fn new() -> Self {
        Self {
            agent: new_http_agent(Some(REMOTE_CONNECT_TIMEOUT), None),
            user_agent: HeaderValue::from_static(concat!("Fulgur/", env!("CARGO_PKG_VERSION"))),
        }
    }
}

impl Default for FileAwareHttpClient {
    fn default() -> Self {
        Self::new()
    }
}

/// Largest local image the Markdown preview will load into memory.
const MAX_LOCAL_IMAGE_BYTES: u64 = 32 * 1024 * 1024;

/// Largest remote response body read into memory.
///
/// One byte above the image limit, so a caller that caps its own read (the
/// GPUI image loader does) still sees that the image was too large.
const MAX_REMOTE_BODY_BYTES: u64 = MAX_LOCAL_IMAGE_BYTES + 1;

/// Maximum time to open a connection to a remote image host.
const REMOTE_CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// Redirects followed for [`RedirectPolicy::FollowAll`], ureq's own default.
const MAX_FOLLOWED_REDIRECTS: u32 = 10;

/// Return whether `uri` addresses a local file.
///
/// ### Arguments
/// - `uri`: The request target.
///
/// ### Returns
/// - `true`: The scheme is `file`.
/// - `false`: Any other scheme.
fn is_file_uri(uri: &str) -> bool {
    uri.get(..7)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("file://"))
}

/// Give a hostless `file:///` URL the `localhost` host.
///
/// The GPUI image loader parses every image URI as an `http::Uri` before
/// calling [`FileAwareHttpClient::send`], and that parser rejects a `file`
/// URL without a host, so `file:///a.png` never reaches the client.
/// `file://localhost/a.png` names the same file and parses.
///
/// ### Arguments
/// - `url`: A `file` URL, with or without a host.
///
/// ### Returns
/// - `String`: The URL with `localhost` as its host when it had none,
///   otherwise unchanged (a remote host is refused later by `send`).
pub(crate) fn loadable_file_url(mut url: Url) -> String {
    if url.host_str().is_none_or(str::is_empty) {
        // A `file` URL always accepts a host, so this cannot fail.
        let _ = url.set_host(Some("localhost"));
    }
    url.into()
}

/// Return how many redirects ureq follows for a GPUI redirect policy.
///
/// ### Arguments
/// - `policy`: The policy GPUI attached to the request, `None` when absent.
///
/// ### Returns
/// - `u32`: The redirect limit, `0` to return a redirect response as is.
fn redirect_limit(policy: Option<&RedirectPolicy>) -> u32 {
    match policy {
        None | Some(RedirectPolicy::NoFollow) => 0,
        Some(RedirectPolicy::FollowLimit(limit)) => *limit,
        Some(RedirectPolicy::FollowAll) => MAX_FOLLOWED_REDIRECTS,
    }
}

/// Send a remote request on the calling thread and buffer its response.
///
/// The response is returned whatever its status, so the caller can read an
/// error body, and its body is read up to [`MAX_REMOTE_BODY_BYTES`]. A
/// successful body that is not a raster image comes back as an isolated SVG.
///
/// ### Arguments
/// - `agent`: The agent the request runs on.
/// - `request`: The request, with its body already read into memory.
///
/// ### Errors
/// Returns an error when the connection, TLS, a timeout or the body read fails.
///
/// ### Returns
/// - `Ok(Response<AsyncBody>)`: The status, headers and buffered body.
/// - `Err(anyhow::Error)`: The request could not be completed.
fn run_remote_request(
    agent: &ureq::Agent,
    request: Request<Vec<u8>>,
) -> anyhow::Result<Response<AsyncBody>> {
    let uri = request.uri().to_string();
    let max_redirects = redirect_limit(request.extensions().get::<RedirectPolicy>());
    let timeout = request
        .extensions()
        .get::<RequestTimeout>()
        .map(|RequestTimeout(timeout)| *timeout);
    let request = agent
        .configure_request(request)
        .http_status_as_error(false)
        .max_redirects(max_redirects)
        .max_redirects_will_error(false)
        .timeout_global(timeout)
        .build();

    let response = agent
        .run(request)
        .map_err(|e| anyhow::anyhow!("requesting {uri}: {e}"))?;
    let (mut parts, body) = response.into_parts();
    let mut bytes = Vec::new();
    body.into_reader()
        .take(MAX_REMOTE_BODY_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|e| anyhow::anyhow!("reading the response of {uri}: {e}"))?;
    if parts.status.is_success() {
        bytes = isolate_unless_raster(bytes);
        parts.headers.remove(CONTENT_LENGTH);
    }
    Ok(Response::from_parts(parts, AsyncBody::from(bytes)))
}

/// Return whether `path` targets a network share or uses a verbatim prefix.
///
/// On Windows, opening a UNC path (`\\server\share`) connects to the remote
/// host over SMB and leaks the user's NTLM credentials, and verbatim prefixes
/// (`\\?\`, `\\.\`) bypass normal path handling. Only plain drive-letter
/// paths are treated as local. Paths never carry a prefix on other platforms.
///
/// ### Arguments
/// - `path`: The filesystem path to classify.
///
/// ### Returns
/// - `true`: The path starts with a UNC, verbatim, or device prefix.
/// - `false`: The path is a plain local path.
pub(crate) fn is_network_or_verbatim_path(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(Component::Prefix(prefix)) if !matches!(prefix.kind(), Prefix::Disk(_))
    )
}

/// Build a synthetic HTTP response carrying a local file read from `uri`.
///
/// Only regular files on the local machine up to [`MAX_LOCAL_IMAGE_BYTES`] are
/// served, so an untrusted document cannot make the preview read a device
/// (`/dev/zero`), block on a FIFO, load a huge file, or reach a network share.
///
/// ### Arguments
/// - `uri`: A `file://` URI pointing at a local file.
///
/// ### Returns
/// - `Ok(Response<AsyncBody>)`: A `200 OK` response whose body is the image.
/// - `Err(anyhow::Error)`: The URI could not be parsed, names a remote host, a
///   network path, a non-regular or oversized file, or the file could not be read.
fn read_file_uri(uri: &str) -> anyhow::Result<Response<AsyncBody>> {
    let url = Url::parse(uri).map_err(|e| anyhow::anyhow!("invalid file URL {uri}: {e}"))?;
    if let Some(host) = url.host_str()
        && !host.is_empty()
        && !host.eq_ignore_ascii_case("localhost")
    {
        anyhow::bail!("file URL names a remote host: {uri}");
    }
    let path = url
        .to_file_path()
        .map_err(|()| anyhow::anyhow!("file URL is not a local path: {uri}"))?;
    if is_network_or_verbatim_path(&path) {
        anyhow::bail!("file URL is not a plain local path: {uri}");
    }

    let metadata = std::fs::metadata(&path)
        .map_err(|e| anyhow::anyhow!("reading metadata of {}: {e}", path.display()))?;
    if !metadata.is_file() {
        anyhow::bail!("not a regular file: {}", path.display());
    }
    if metadata.len() > MAX_LOCAL_IMAGE_BYTES {
        anyhow::bail!(
            "{} is {} bytes, above the {MAX_LOCAL_IMAGE_BYTES} bytes image limit",
            path.display(),
            metadata.len()
        );
    }

    let file = File::open(&path).map_err(|e| anyhow::anyhow!("opening {}: {e}", path.display()))?;
    let mut bytes = Vec::new();
    file.take(MAX_LOCAL_IMAGE_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| anyhow::anyhow!("reading {}: {e}", path.display()))?;
    if bytes.len() as u64 > MAX_LOCAL_IMAGE_BYTES {
        anyhow::bail!(
            "{} grew above the {MAX_LOCAL_IMAGE_BYTES} bytes image limit while reading",
            path.display()
        );
    }

    Response::builder()
        .status(StatusCode::OK)
        .body(AsyncBody::from(isolate_unless_raster(bytes)))
        .map_err(|e| anyhow::anyhow!("building file response for {uri}: {e}"))
}

impl HttpClient for FileAwareHttpClient {
    fn user_agent(&self) -> Option<&HeaderValue> {
        Some(&self.user_agent)
    }

    fn proxy(&self) -> Option<&Url> {
        None
    }

    fn send(
        &self,
        req: Request<AsyncBody>,
    ) -> BoxFuture<'static, anyhow::Result<Response<AsyncBody>>> {
        let uri = req.uri().to_string();
        if is_file_uri(&uri) {
            return Box::pin(async move { read_file_uri(&uri) });
        }

        let agent = self.agent.clone();
        let user_agent = self.user_agent.clone();
        Box::pin(async move {
            let (mut parts, mut body) = req.into_parts();
            parts.headers.entry(USER_AGENT).or_insert(user_agent);
            let mut bytes = Vec::new();
            body.read_to_end(&mut bytes)
                .await
                .map_err(|e| anyhow::anyhow!("reading the request body for {uri}: {e}"))?;
            let request = Request::from_parts(parts, bytes);

            let (response_tx, response_rx) = oneshot::channel();
            std::thread::Builder::new()
                .name("fulgur-image-fetch".into())
                .spawn(move || {
                    let _ = response_tx.send(run_remote_request(&agent, request));
                })
                .map_err(|e| anyhow::anyhow!("starting the request thread for {uri}: {e}"))?;
            response_rx
                .await
                .map_err(|_| anyhow::anyhow!("the request thread for {uri} stopped"))?
        })
    }
}

#[cfg(test)]
mod tests;
