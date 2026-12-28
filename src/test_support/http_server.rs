use std::fmt::Write as _;
use std::io::{BufRead as _, BufReader, ErrorKind, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// Longest wait for a request before the server fails the test instead of hanging it.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// Delay between two checks for an incoming connection.
const ACCEPT_POLL_SLICE: Duration = Duration::from_millis(5);

/// One request received by a test server.
pub(crate) struct ReceivedRequest {
    /// The request line and headers, one per line.
    pub head: String,
    /// The request body, empty when the request has none.
    pub body: String,
}

impl ReceivedRequest {
    /// Tell whether the request targets a method and path.
    ///
    /// ### Arguments
    /// - `route`: The method and path, as in `GET /api/ping`
    ///
    /// ### Returns
    /// - `true`: The request line carries exactly this method and path
    /// - `false`: The request targets something else
    pub(crate) fn is(&self, route: &str) -> bool {
        self.head
            .strip_prefix(route)
            .is_some_and(|rest| rest.starts_with(' '))
    }

    /// Read a request header.
    ///
    /// ### Arguments
    /// - `name`: The header name, in any case
    ///
    /// ### Returns
    /// - `Some(&str)`: The trimmed header value
    /// - `None`: The request does not carry the header
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.head
            .lines()
            .skip(1)
            .filter_map(|line| line.split_once(':'))
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim())
    }
}

/// Build a raw HTTP response that closes its connection.
///
/// ### Arguments
/// - `status`: The status code and reason, as in `200 OK`
/// - `headers`: Extra response headers
/// - `body`: The response body
///
/// ### Returns
/// - `String`: The response, ready to be served
pub(crate) fn http_response(status: &str, headers: &[(&str, &str)], body: &str) -> String {
    let mut response = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        write!(response, "{name}: {value}\r\n").expect("write to a string");
    }
    response.push_str("\r\n");
    response.push_str(body);
    response
}

/// Accept the next connection, failing the test when none comes in time.
///
/// ### Arguments
/// - `listener`: The non-blocking listener to accept from
///
/// ### Returns
/// - `TcpStream`: The accepted connection, in blocking mode
///
/// ### Panics
/// - Panics if no client connects within `REQUEST_TIMEOUT`.
fn accept_request(listener: &TcpListener) -> TcpStream {
    let deadline = Instant::now() + REQUEST_TIMEOUT;
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).expect("blocking stream");
                stream
                    .set_read_timeout(Some(REQUEST_TIMEOUT))
                    .expect("read timeout");
                return stream;
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                assert!(
                    Instant::now() < deadline,
                    "the client sent fewer requests than expected"
                );
                thread::sleep(ACCEPT_POLL_SLICE);
            }
            Err(e) => panic!("accept: {e}"),
        }
    }
}

/// Read one request, head and body, from a connection.
///
/// ### Arguments
/// - `stream`: The connection to read from
///
/// ### Returns
/// - `ReceivedRequest`: The complete request
fn read_request(stream: &TcpStream) -> ReceivedRequest {
    let mut reader = BufReader::new(stream);
    let mut request = ReceivedRequest {
        head: String::new(),
        body: String::new(),
    };
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).expect("read request head");
        if line == "\r\n" || line.is_empty() {
            break;
        }
        request.head.push_str(&line);
    }
    assert!(
        request.header("transfer-encoding").is_none(),
        "the test server only reads bodies with a Content-Length"
    );
    let length = request.header("content-length").map_or(0, |value| {
        value.parse::<usize>().expect("valid Content-Length")
    });
    let mut body = vec![0; length];
    reader.read_exact(&mut body).expect("read request body");
    request.body = String::from_utf8(body).expect("UTF-8 request body");
    request
}

/// Serve a fixed number of requests, letting the caller write each response.
///
/// ### Arguments
/// - `count`: The number of requests to serve, one per connection
/// - `answer`: Writes the raw HTTP response to a request on its connection
///
/// ### Returns
/// - `(String, JoinHandle<Vec<ReceivedRequest>>)`: The server's base URL, and a
///   handle yielding each request once every response is served
fn serve_connections(
    count: usize,
    mut answer: impl FnMut(&ReceivedRequest, &mut TcpStream) + Send + 'static,
) -> (String, JoinHandle<Vec<ReceivedRequest>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    listener.set_nonblocking(true).expect("set nonblocking");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let handle = thread::spawn(move || {
        (0..count)
            .map(|_| {
                let mut stream = accept_request(&listener);
                let request = read_request(&stream);
                answer(&request, &mut stream);
                request
            })
            .collect()
    });
    (base, handle)
}

/// Serve a fixed number of requests, computing each response from its request.
///
/// ### Arguments
/// - `count`: The number of requests to serve, one per connection
/// - `respond`: Builds the raw HTTP response to a request
///
/// ### Returns
/// - `(String, JoinHandle<Vec<ReceivedRequest>>)`: The server's base URL, and a
///   handle yielding each request once every response is served
pub(crate) fn serve_requests(
    count: usize,
    mut respond: impl FnMut(&ReceivedRequest) -> String + Send + 'static,
) -> (String, JoinHandle<Vec<ReceivedRequest>>) {
    serve_connections(count, move |request, stream| {
        stream
            .write_all(respond(request).as_bytes())
            .expect("write");
    })
}

/// Serve one response in equal parts, with a pause before each of them.
///
/// ### Arguments
/// - `response`: The raw HTTP response
/// - `parts`: The number of parts to split the response into
/// - `pause`: The wait before each part
///
/// ### Returns
/// - `(String, JoinHandle<Vec<ReceivedRequest>>)`: The server's base URL, and a
///   handle yielding the request once the response is served
pub(crate) fn serve_slowly(
    response: String,
    parts: usize,
    pause: Duration,
) -> (String, JoinHandle<Vec<ReceivedRequest>>) {
    serve_connections(1, move |_, stream| {
        for part in response.as_bytes().chunks(response.len().div_ceil(parts)) {
            thread::sleep(pause);
            stream.write_all(part).expect("write");
        }
    })
}

/// Serve one canned response per connection, `responses.len()` times.
///
/// ### Arguments
/// - `responses`: The raw HTTP responses, in connection order
///
/// ### Returns
/// - `(String, JoinHandle<Vec<ReceivedRequest>>)`: The server's base URL, and a
///   handle yielding each request once every response is served
pub(crate) fn serve_responses<T: Into<String> + Send + 'static>(
    responses: Vec<T>,
) -> (String, JoinHandle<Vec<ReceivedRequest>>) {
    let count = responses.len();
    let mut responses = responses.into_iter();
    serve_requests(count, move |_| {
        responses.next().expect("one response per request").into()
    })
}
