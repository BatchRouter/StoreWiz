use super::*;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;

/// A tiny web server. `/ok` sends `hello`, `/big` a megabyte, `/away`
/// redirects to plain http, `/slow` sends a little and waits, the rest is 404.
pub(crate) fn serve() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let elsewhere = base.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let elsewhere = elsewhere.clone();
            std::thread::spawn(move || {
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut first = String::new();
                reader.read_line(&mut first).unwrap();
                let mut line = String::new();
                while reader.read_line(&mut line).unwrap_or(0) > 2 {
                    line.clear();
                }
                let path = first.split(' ').nth(1).unwrap_or("").to_owned();
                let head = |status: &str, length: usize| {
                    format!(
                        "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                    )
                };
                let reply = match path.as_str() {
                    "/ok" => head("200 OK", 5) + "hello",
                    // No length, so the limit has to be counted here.
                    "/big" => {
                        "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".to_owned()
                            + &"x".repeat(1 << 20)
                    }
                    "/away" => format!(
                        "HTTP/1.1 302 Found\r\nLocation: {elsewhere}/ok\r\nContent-Length: 0\r\n\r\n"
                    ),
                    "/slow" => head("200 OK", 100) + "part",
                    _ => head("404 Not Found", 0),
                };
                let _ = stream.write_all(reply.as_bytes());
                if path == "/slow" {
                    std::thread::sleep(Duration::from_secs(20));
                }
            });
        }
    });
    base
}

fn message(result: Result<Vec<u8>, Failure>) -> String {
    match result {
        Err(Failure::Message(message)) => message,
        other => panic!("{other:?}"),
    }
}

#[test]
fn downloads_and_hashes() {
    let base = serve();
    let mut out = Vec::new();
    let (length, hash) = download(
        &format!("{base}/ok"),
        true,
        5,
        None,
        &mut out,
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    assert_eq!((out.as_slice(), length), (b"hello".as_slice(), 5));
    assert_eq!(hash, sha256(b"hello"));
    assert_ne!(hash, sha256(b"hellO"));
}

#[test]
fn plain_http_is_refused_unless_it_is_the_test_server() {
    let base = serve();
    assert_eq!(
        message(fetch(
            &format!("{base}/ok"),
            false,
            10,
            &AtomicBool::new(false)
        )),
        "Only https addresses can be used."
    );
    assert!(
        message(fetch(
            "http://example.org/",
            true,
            10,
            &AtomicBool::new(false)
        ))
        .starts_with("Only https")
    );
    assert!(
        message(fetch(
            "file:///etc/passwd",
            true,
            10,
            &AtomicBool::new(false)
        ))
        .starts_with("Only https")
    );
}

#[test]
fn a_redirect_to_plain_http_is_refused() {
    let base = serve();
    assert!(
        message(fetch(
            &format!("{base}/away"),
            true,
            10,
            &AtomicBool::new(false)
        ))
        .contains("not allowed")
    );
}

#[test]
fn too_large_and_missing() {
    let base = serve();
    assert_eq!(
        message(fetch(
            &format!("{base}/ok"),
            true,
            4,
            &AtomicBool::new(false)
        )),
        TOO_LARGE
    );
    assert_eq!(
        message(fetch(
            &format!("{base}/big"),
            true,
            1000,
            &AtomicBool::new(false)
        )),
        TOO_LARGE
    );
    assert!(
        message(fetch(
            &format!("{base}/no"),
            true,
            10,
            &AtomicBool::new(false)
        ))
        .contains("does not have")
    );
    assert!(
        message(fetch(
            "http://127.0.0.1:1/",
            true,
            10,
            &AtomicBool::new(false)
        ))
        .starts_with("No connection")
    );
}

#[test]
fn cancel_works_while_the_server_is_silent() {
    let base = serve();
    let cancel = AtomicBool::new(false);
    let started = std::time::Instant::now();
    let result = download(
        &format!("{base}/slow"),
        true,
        100,
        None,
        &mut Vec::new(),
        &cancel,
        &|_| cancel.store(true, Ordering::Relaxed),
    );
    assert_eq!(result, Err(Failure::Cancelled));
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn a_download_that_takes_too_long_is_stopped() {
    let base = serve();
    let started = std::time::Instant::now();
    let result = download(
        &format!("{base}/slow"),
        true,
        100,
        Some(Duration::from_secs(1)),
        &mut Vec::new(),
        &AtomicBool::new(false),
        &|_| {},
    );
    assert_eq!(
        result,
        Err("The server stopped answering. Try again.".into())
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}
