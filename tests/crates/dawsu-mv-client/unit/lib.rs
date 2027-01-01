use super::*;
#[test]
fn rejects_server_failures_and_slow_reads() {
    for response in ["HTTP/1.1 500 Error\r\n\r\n", "HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n{"] {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            for (verb, reply) in [("GET /health", "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n"), ("POST /beatmap/runChecks", response)] {
                let (mut sock, _) = listener.accept().unwrap();
                let mut r = BufReader::new(&sock);
                assert!(line(&mut r).unwrap().starts_with(verb));
                let mut len = 0;
                loop {
                    let s = line(&mut r).unwrap();
                    if s.is_empty() {
                        break;
                    }
                    if let Some(n) = s.strip_prefix("Content-Length: ") {
                        len = n.parse().unwrap()
                    }
                }
                let mut bytes = vec![0; len];
                r.read_exact(&mut bytes).unwrap();
                if len > 0 {
                    let payload: Value = serde_json::from_slice(&bytes).unwrap();
                    assert_eq!(payload["Folder"], "copy");
                    assert_eq!(payload["CreateSnapshot"], false);
                }
                sock.write_all(reply.as_bytes()).unwrap();
            }
        });
        assert!(matches!(verify(Path::new("copy"), addr), Outcome::Failed(_)));
        server.join().unwrap();
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let _peer = listener.accept().unwrap();
    let mut conn = Connection(stream, Instant::now() + Duration::from_millis(30));
    assert!(conn.read_exact(&mut [0]).is_err());
    let addr = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    assert!(matches!(verify(Path::new("."), addr), Outcome::Offline));
    assert!(matches!(verify(Path::new("."), "192.0.2.1:5005".parse().unwrap()), Outcome::Failed(_)));
}
#[test]
fn reports_are_read_whole_or_refused_and_jump_to_the_right_time() {
    assert_eq!(remaining(Instant::now()).unwrap_err().kind(), io::ErrorKind::TimedOut);
    assert!(body(&b"HTTP/1.1 302 Found\r\nLocation: /other\r\n\r\n"[..]).is_err());
    assert_eq!(body(&b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2;ext=1\r\nok\r\n0\r\n\r\n"[..]).unwrap(), b"ok");
    assert!(body(&b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n1000001\r\n"[..]).is_err());
    let eof = (&b"HTTP/1.1 200 OK\r\n\r\n"[..]).chain(io::repeat(0).take(CAP as u64 + 1));
    assert!(body(BufReader::new(eof)).is_err());
    for s in ["Content-Length: 2\r\n\r\nok", "Transfer-Encoding: chunked\r\n\r\n2\r\nok\r\n0\r\n\r\n", "\r\nok"] {
        assert_eq!(body(format!("HTTP/1.1 200 OK\r\n{s}").as_bytes()).unwrap(), b"ok")
    }
    for s in ["Content-Length: 16777217\r\n\r\n", "Content-Length: 2\r\n\r\nx", "Transfer-Encoding: chunked\r\n\r\nxyz\r\n"] {
        assert!(body(format!("HTTP/1.1 200 OK\r\n{s}").as_bytes()).is_err())
    }
    let results = ["Info", "Check", "Error", "Minor", "Warning", "Problem"].map(|level| json!({"level":level,"message":"🎵 123:01:005"}));
    let r = parse(json!({"general":{"checkResults":results},"difficulties":[{"category":"Hard","checkResults":results}]}).to_string().as_bytes()).unwrap();
    assert_eq!(r.counts, [2; 4]);
    assert_eq!(r.rows[0].seek("General"), None);
    assert_eq!(r.rows[6].seek("Easy"), None);
    assert_eq!(r.rows[6].seek("Hard"), Some(7381005));
    assert!(parse(b"{}").is_err());
}
#[test]
#[ignore = "isolated MV server and fixture copy required"]
fn copied_map() {
    let Outcome::Ready(r) = verify(Path::new(&std::env::var("RC_COPY").unwrap()), std::env::var("RC_ADDR").unwrap().parse().unwrap()) else {
        panic!("MV failed")
    };
    println!("{:?} rows {}", r.counts, r.rows.len());
    assert!(!r.rows.is_empty());
}
