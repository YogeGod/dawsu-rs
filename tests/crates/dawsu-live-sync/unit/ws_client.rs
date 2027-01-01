use super::*;
use std::net::TcpListener;

fn server_frame(fin: bool, opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    out.push((if fin { 0x80 } else { 0 }) | (opcode & 0x0f));
    if payload.len() <= 125 {
        out.push(payload.len() as u8);
    } else if payload.len() <= usize::from(u16::MAX) {
        out.push(126);
        out.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    out
}

fn accept_ws_handshake(stream: &mut TcpStream) -> String {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    while !buf.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).unwrap();
        buf.push(byte[0]);
    }
    let req = String::from_utf8(buf).unwrap();
    let key = req
        .lines()
        .find_map(|l| {
            let (name, val) = l.split_once(':')?;
            name.trim().eq_ignore_ascii_case("Sec-WebSocket-Key").then(|| val.trim().to_owned())
        })
        .expect("client must send Sec-WebSocket-Key");
    compute_ws_accept(&key)
}

#[test]
fn handles_trailing_bytes_16bit_payload_fragmentation_and_masked_pong() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let big_payload = "x".repeat(300);
    let big_clone = big_payload.clone();

    let server = thread::spawn(move || {
        let (mut sock, _) = listener.accept().unwrap();
        let accept = accept_ws_handshake(&mut sock);

        // Send HTTP 101 + trailing first WebSocket frame in a SINGLE write!
        let mut combined =
            format!("HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n").into_bytes();
        combined.extend_from_slice(&server_frame(true, 0x1, b"trailing-ok"));
        sock.write_all(&combined).unwrap();
        sock.flush().unwrap();

        // Send a 16-bit length (>125 bytes) text frame.
        sock.write_all(&server_frame(true, 0x1, big_clone.as_bytes())).unwrap();

        // Send a fragmented message with an interleaved Ping control frame in the middle!
        sock.write_all(&server_frame(false, 0x1, b"hello ")).unwrap();
        sock.write_all(&server_frame(true, 0x9, b"ping!")).unwrap();
        sock.write_all(&server_frame(true, 0x0, b"world")).unwrap();
        sock.flush().unwrap();

        // Verify client replied with a MASKED Pong echoing "ping!".
        let mut hdr = [0u8; 2];
        sock.read_exact(&mut hdr).unwrap();
        assert_eq!(hdr[0], 0x8A, "expected FIN + Pong opcode");
        assert_eq!(hdr[1] & 0x80, 0x80, "client Pong MUST set MASK bit");
        let plen = usize::from(hdr[1] & 0x7f);
        assert_eq!(plen, 5);
        let mut mask = [0u8; 4];
        sock.read_exact(&mut mask).unwrap();
        let mut body = vec![0u8; plen];
        sock.read_exact(&mut body).unwrap();
        for (i, b) in body.iter_mut().enumerate() {
            *b ^= mask[i & 3];
        }
        assert_eq!(&body, b"ping!");

        // Send a Close frame.
        sock.write_all(&server_frame(true, 0x8, &[])).unwrap();
        sock.flush().unwrap();
    });

    let stop = AtomicBool::new(false);
    let (mut reader, mut writer) = connect_loopback_ws(port, "/websocket/v2/precise", &stop).unwrap();
    assert_eq!(read_next_text_message(&mut reader, &mut writer, &stop).unwrap(), "trailing-ok");
    assert_eq!(read_next_text_message(&mut reader, &mut writer, &stop).unwrap(), big_payload);
    assert_eq!(read_next_text_message(&mut reader, &mut writer, &stop).unwrap(), "hello world");
    assert_eq!(read_next_text_message(&mut reader, &mut writer, &stop), Err(WsError::Closed));
    server.join().unwrap();
}

#[test]
fn a_wrong_answer_or_a_message_that_is_too_long_ends_the_connection() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();

    let server = thread::spawn(move || {
        // Connection 1: bad Sec-WebSocket-Accept.
        let (mut s1, _) = listener.accept().unwrap();
        let _ = accept_ws_handshake(&mut s1);
        s1.write_all(b"HTTP/1.1 101 Switching Protocols\r\nSec-WebSocket-Accept: wrong\r\n\r\n").unwrap();

        // Connection 2: valid handshake, followed by an oversize 64-bit frame header (>4 MiB).
        let (mut s2, _) = listener.accept().unwrap();
        let accept = accept_ws_handshake(&mut s2);
        let resp = format!("HTTP/1.1 101 Switching Protocols\r\nSec-WebSocket-Accept: {accept}\r\n\r\n");
        s2.write_all(resp.as_bytes()).unwrap();
        let mut bad_hdr = vec![0x81u8, 127u8];
        bad_hdr.extend_from_slice(&((MAX_FRAME_BYTES as u64) + 1).to_be_bytes());
        s2.write_all(&bad_hdr).unwrap();
        s2.flush().unwrap();
    });

    let stop = AtomicBool::new(false);
    assert!(matches!(connect_loopback_ws(port, "/websocket/v2", &stop), Err(WsError::Handshake)));

    let (mut reader, mut writer) = connect_loopback_ws(port, "/websocket/v2", &stop).unwrap();
    assert_eq!(read_next_text_message(&mut reader, &mut writer, &stop), Err(WsError::FrameTooLarge));
    server.join().unwrap();

    // The right answer, from RFC 6455.
    assert_eq!(compute_ws_accept("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
}

#[test]
fn live_sync_client_drops_cleanly_within_250ms() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server_stop = Arc::new(AtomicBool::new(false));
    let server_flag = Arc::clone(&server_stop);

    let server = thread::spawn(move || {
        let _ = listener.set_nonblocking(true);
        let mut held = Vec::new();
        while !server_flag.load(Ordering::Relaxed) {
            if let Ok((mut sock, _)) = listener.accept() {
                let _ = sock.set_nonblocking(false);
                let accept = accept_ws_handshake(&mut sock);
                let resp = format!("HTTP/1.1 101 Switching Protocols\r\nSec-WebSocket-Accept: {accept}\r\n\r\n");
                let _ = sock.write_all(resp.as_bytes());
                let _ = sock.flush();
                held.push(sock);
            } else {
                thread::sleep(Duration::from_millis(5));
            }
        }
    });

    let client = LiveSyncClient::start_with_wake(port, None);
    // Wait briefly for both endpoints to connect so shutdown exercises active-socket wakeup.
    let wait_start = Instant::now();
    let mut connected_count = 0usize;
    while connected_count < 2 && wait_start.elapsed() < Duration::from_secs(1) {
        if matches!(client.try_recv(), Some(WsEvent::Connected { .. })) {
            connected_count += 1;
        } else {
            thread::sleep(Duration::from_millis(5));
        }
    }
    assert_eq!(connected_count, 2, "expected both endpoints to connect");

    let drop_start = Instant::now();
    drop(client);
    let elapsed = drop_start.elapsed();
    assert!(elapsed <= Duration::from_millis(250), "LiveSyncClient::drop took {elapsed:?} (>250 ms)");

    server_stop.store(true, Ordering::Relaxed);
    server.join().unwrap();
}
