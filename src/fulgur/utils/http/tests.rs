use super::*;
use crate::fulgur::utils::svg_isolation::{
    isolate_svg,
    test_helpers::{renders_blank, svg_reading_a_local_file},
};
use std::io::Write as _;

/// Serve one canned response per connection, `responses.len()` times, and
/// return the server's base URL and a handle yielding each request head.
fn serve_responses(responses: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<String>>) {
    use std::io::{BufRead as _, BufReader};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let handle = std::thread::spawn(move || {
        let mut heads = Vec::new();
        for response in responses {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut reader = BufReader::new(stream.try_clone().expect("clone"));
            let mut head = String::new();
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).expect("read request");
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                head.push_str(&line);
            }
            heads.push(head);
            stream.write_all(response.as_bytes()).expect("write");
        }
        heads
    });
    (base, handle)
}

fn send_get(
    client: &FileAwareHttpClient,
    uri: &str,
    policy: RedirectPolicy,
) -> (StatusCode, Vec<u8>, Option<String>) {
    let request = Request::get(uri)
        .extension(policy)
        .body(AsyncBody::default())
        .expect("request");
    let mut response = futures::executor::block_on(client.send(request)).expect("response");
    let location = response
        .headers()
        .get("location")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let mut body = Vec::new();
    futures::executor::block_on(response.body_mut().read_to_end(&mut body)).expect("body");
    (response.status(), body, location)
}

#[test]
fn send_returns_remote_body_and_user_agent() {
    let (base, server) = serve_responses(vec![
        "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nGIF89a",
    ]);
    let client = FileAwareHttpClient::new();
    let (status, body, _) = send_get(&client, &format!("{base}/a.png"), RedirectPolicy::FollowAll);
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"GIF89a");
    let heads = server.join().expect("server");
    let expected_agent = concat!("user-agent: Fulgur/", env!("CARGO_PKG_VERSION"));
    assert!(
        heads[0]
            .to_ascii_lowercase()
            .contains(&expected_agent.to_ascii_lowercase()),
        "{}",
        heads[0]
    );
}

#[test]
fn send_returns_error_status_as_a_response() {
    let (base, server) = serve_responses(vec![
        "HTTP/1.1 404 Not Found\r\nContent-Length: 7\r\nConnection: close\r\n\r\nmissing",
    ]);
    let client = FileAwareHttpClient::new();
    let (status, body, _) = send_get(&client, &format!("{base}/a.png"), RedirectPolicy::FollowAll);
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(body, b"missing");
    server.join().expect("server");
}

#[test]
fn send_follows_redirects_only_when_asked() {
    let redirect =
        "HTTP/1.1 302 Found\r\nLocation: /b.png\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let (base, server) = serve_responses(vec![
        redirect,
        "HTTP/1.1 200 OK\r\nContent-Length: 6\r\nConnection: close\r\n\r\nGIF89a",
        redirect,
    ]);
    let client = FileAwareHttpClient::new();

    let (status, body, _) = send_get(&client, &format!("{base}/a.png"), RedirectPolicy::FollowAll);
    assert_eq!(
        (status, body.as_slice()),
        (StatusCode::OK, b"GIF89a".as_slice())
    );

    let (status, _, location) =
        send_get(&client, &format!("{base}/a.png"), RedirectPolicy::NoFollow);
    assert_eq!(status, StatusCode::FOUND);
    assert_eq!(location.as_deref(), Some("/b.png"));
    server.join().expect("server");
}

#[test]
fn send_serves_localhost_file_urls_from_disk() {
    let mut file = tempfile::NamedTempFile::new().expect("temp file");
    file.write_all(b"GIF89a-local-image").expect("write");
    let uri = loadable_file_url(Url::from_file_path(file.path()).expect("file url"));
    let client = FileAwareHttpClient::new();
    let (status, body, _) = send_get(&client, &uri, RedirectPolicy::FollowAll);
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"GIF89a-local-image");
}

#[test]
fn send_isolates_a_local_svg() {
    let dir = tempfile::tempdir().expect("temp dir");
    let svg = svg_reading_a_local_file(dir.path());
    let path = dir.path().join("image.svg");
    std::fs::write(&path, &svg).expect("write");
    let uri = loadable_file_url(Url::from_file_path(&path).expect("file url"));
    let client = FileAwareHttpClient::new();
    let (status, body, _) = send_get(&client, &uri, RedirectPolicy::FollowAll);
    assert_eq!(status, StatusCode::OK);
    assert!(!renders_blank(svg.as_bytes()));
    assert!(renders_blank(&body));
}

#[test]
fn send_isolates_a_remote_svg() {
    let (base, server) = serve_responses(vec![
        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: 6\r\nConnection: close\r\n\r\n<svg/>",
    ]);
    let client = FileAwareHttpClient::new();
    let (status, body, _) = send_get(&client, &format!("{base}/a.png"), RedirectPolicy::FollowAll);
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, isolate_svg(b"<svg/>"));
    server.join().expect("server");
}

#[test]
fn loadable_file_url_adds_localhost_only_to_hostless_urls() {
    let hostless = Url::parse("file:///docs/a%20b.png").expect("url");
    let loadable = loadable_file_url(hostless);
    assert_eq!(loadable, "file://localhost/docs/a%20b.png");
    assert!(loadable.parse::<gpui_kit::http_client::Uri>().is_ok());

    let remote = Url::parse("file://attacker/share/x.png").expect("url");
    assert_eq!(loadable_file_url(remote), "file://attacker/share/x.png");
}

#[test]
fn redirect_limit_maps_every_policy() {
    assert_eq!(redirect_limit(None), 0);
    assert_eq!(redirect_limit(Some(&RedirectPolicy::NoFollow)), 0);
    assert_eq!(redirect_limit(Some(&RedirectPolicy::FollowLimit(3))), 3);
    assert_eq!(
        redirect_limit(Some(&RedirectPolicy::FollowAll)),
        MAX_FOLLOWED_REDIRECTS
    );
}

fn read_file_uri_error(uri: &str) -> String {
    match read_file_uri(uri) {
        Ok(_) => panic!("expected {uri} to be rejected"),
        Err(error) => error.to_string(),
    }
}

#[test]
fn read_file_uri_serves_local_bytes() {
    let mut file = tempfile::NamedTempFile::new().expect("temp file");
    file.write_all(b"GIF89a-local-image").expect("write");
    let url = Url::from_file_path(file.path()).expect("file url");

    let response = read_file_uri(url.as_str()).expect("response");
    assert_eq!(response.status(), StatusCode::OK);

    let mut body = Vec::new();
    futures::executor::block_on(response.into_body().read_to_end(&mut body)).expect("read body");
    assert_eq!(body, b"GIF89a-local-image");
}

#[test]
fn read_file_uri_rejects_missing_file() {
    let missing = std::env::temp_dir().join("fulgur-nonexistent-image.png");
    let _ = std::fs::remove_file(&missing);
    let url = Url::from_file_path(&missing).expect("file url");
    assert!(read_file_uri(url.as_str()).is_err());
}

#[test]
fn read_file_uri_rejects_remote_host() {
    let error = read_file_uri_error("file://attacker/share/x.png");
    assert!(error.contains("remote host"), "{error}");
}

#[test]
fn read_file_uri_accepts_localhost_host() {
    let mut file = tempfile::NamedTempFile::new().expect("temp file");
    file.write_all(b"bytes").expect("write");
    let mut url = Url::from_file_path(file.path()).expect("file url");
    url.set_host(Some("localhost")).expect("set host");
    assert!(read_file_uri(url.as_str()).is_ok());
}

#[test]
fn read_file_uri_rejects_directory() {
    let dir = tempfile::tempdir().expect("temp dir");
    let url = Url::from_directory_path(dir.path()).expect("dir url");
    let error = read_file_uri_error(url.as_str());
    assert!(error.contains("not a regular file"), "{error}");
}

#[cfg(unix)]
#[test]
fn read_file_uri_rejects_dev_zero() {
    let error = read_file_uri_error("file:///dev/zero");
    assert!(error.contains("not a regular file"), "{error}");
}

#[test]
fn read_file_uri_rejects_oversized_file() {
    let file = tempfile::NamedTempFile::new().expect("temp file");
    file.as_file()
        .set_len(MAX_LOCAL_IMAGE_BYTES + 1)
        .expect("grow sparse file");
    let url = Url::from_file_path(file.path()).expect("file url");
    let error = read_file_uri_error(url.as_str());
    assert!(error.contains("image limit"), "{error}");
}

#[test]
fn plain_local_paths_are_not_network_paths() {
    let local = std::env::temp_dir().join("image.png");
    assert!(!is_network_or_verbatim_path(&local));
}

#[cfg(windows)]
#[test]
fn unc_and_verbatim_paths_are_network_paths() {
    assert!(is_network_or_verbatim_path(Path::new(
        r"\\attacker\share\x.png"
    )));
    assert!(is_network_or_verbatim_path(Path::new(r"\\?\C:\x.png")));
    assert!(is_network_or_verbatim_path(Path::new(r"\\.\pipe\x")));
    assert!(!is_network_or_verbatim_path(Path::new(r"C:\x.png")));
}
