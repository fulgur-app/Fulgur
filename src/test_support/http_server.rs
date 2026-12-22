use std::io::{BufRead as _, BufReader, Write as _};
use std::net::TcpListener;
use std::thread::{self, JoinHandle};

/// Serve one canned response per connection, `responses.len()` times.
///
/// ### Arguments
/// - `responses`: The raw HTTP responses, in connection order
///
/// ### Returns
/// - `(String, JoinHandle<Vec<String>>)`: The server's base URL, and a handle
///   yielding each request head once every response is served
pub(crate) fn serve_responses(responses: Vec<&'static str>) -> (String, JoinHandle<Vec<String>>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
    let base = format!("http://{}", listener.local_addr().expect("addr"));
    let handle = thread::spawn(move || {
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
