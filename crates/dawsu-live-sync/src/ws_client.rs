//! Hardened zero-dependency RFC 6455 loopback WebSocket client for `tosu`.
//!
//! Connects exclusively to `127.0.0.1:<port>` (`/websocket/v2` and `/websocket/v2/precise`),
//! verifies HTTP `101 Switching Protocols` + `Sec-WebSocket-Accept`, preserves trailing bytes
//! buffered after HTTP headers, caps frames at 4 MiB, replies to server Pings with masked Pongs,
//! and shuts down cleanly within 250 ms on [`Drop`].

use crate::protocol::{ExternalHitDelta, TosuSnapshot, parse_precise_json, parse_v2_json};
use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const CONNECT_TIMEOUT: Duration = Duration::from_millis(150);
const READ_TIMEOUT: Duration = Duration::from_millis(100);
const WRITE_TIMEOUT: Duration = Duration::from_millis(500);
const BACKOFF_SLICE: Duration = Duration::from_millis(50);
const INITIAL_BACKOFF: Duration = Duration::from_millis(250);
const MAX_BACKOFF: Duration = Duration::from_millis(2_000);
const MAX_HEADER_BYTES: usize = 16 * 1024;
const MAX_HEADER_LINES: usize = 64;
const MAX_FRAME_BYTES: usize = 4 * 1024 * 1024;
const CHANNEL_CAPACITY: usize = 128;
const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

static NONCE_SEQ: AtomicU64 = AtomicU64::new(1);

/// Which `tosu` loopback endpoint produced an event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    V2,
    Precise,
}

impl Endpoint {
    pub const fn path(self) -> &'static str {
        match self {
            Self::V2 => "/websocket/v2",
            Self::Precise => "/websocket/v2/precise",
        }
    }

    const fn thread_name(self) -> &'static str {
        match self {
            Self::V2 => "dawsu-live-sync-v2",
            Self::Precise => "dawsu-live-sync-precise",
        }
    }
}

/// Non-blocking events pushed from the background WebSocket workers to `Application::poll()`.
#[derive(Debug, Clone)]
pub enum WsEvent {
    Connected { endpoint: Endpoint },
    Disconnected { endpoint: Endpoint },
    V2Snapshot { snapshot: Box<TosuSnapshot>, received_at: Instant },
    PreciseTick { current_time_ms: f64, received_at: Instant },
    ExternalDelta { delta: ExternalHitDelta, received_at: Instant },
}

pub type WakeCallback = Arc<dyn Fn() + Send + Sync>;

/// Dual-endpoint background WebSocket client connecting exclusively to `127.0.0.1:<port>`.
pub struct LiveSyncClient {
    port: u16,
    rx: mpsc::Receiver<WsEvent>,
    stop: Arc<AtomicBool>,
    active_streams: Vec<Arc<Mutex<Option<TcpStream>>>>,
    workers: Vec<JoinHandle<()>>,
}

impl LiveSyncClient {
    /// Starts background reader threads for `/websocket/v2` and `/websocket/v2/precise` on `127.0.0.1:<port>`.
    pub fn start(port: u16) -> Self {
        Self::start_with_wake(port, None)
    }

    /// Like [`Self::start`], invoking `wake` whenever a WebSocket event arrives so the UI thread
    /// can repaint immediately instead of waiting for an idle poll timer.
    pub fn start_with_wake(port: u16, wake: Option<WakeCallback>) -> Self {
        let (tx, rx) = mpsc::sync_channel(CHANNEL_CAPACITY);
        let stop = Arc::new(AtomicBool::new(false));
        let mut active_streams = Vec::with_capacity(2);
        let mut workers = Vec::with_capacity(2);

        for endpoint in [Endpoint::V2, Endpoint::Precise] {
            let slot = Arc::new(Mutex::new(None));
            active_streams.push(Arc::clone(&slot));
            let worker_tx = tx.clone();
            let worker_stop = Arc::clone(&stop);
            let worker_wake = wake.clone();
            let builder = thread::Builder::new().name(endpoint.thread_name().to_owned());
            if let Ok(handle) = builder.spawn(move || run_endpoint_loop(port, endpoint, worker_stop, slot, worker_tx, worker_wake)) {
                workers.push(handle);
            }
        }

        Self { port, rx, stop, active_streams, workers }
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// Non-blocking poll for the next WebSocket event (`<0.1 ms`).
    pub fn try_recv(&self) -> Option<WsEvent> {
        self.rx.try_recv().ok()
    }

    /// Non-blocking signal to stop workers and close active sockets without joining threads.
    pub fn request_stop(&mut self) {
        self.stop.store(true, Ordering::Release);
        for slot in &self.active_streams {
            if let Ok(mut guard) = slot.lock()
                && let Some(stream) = guard.take()
            {
                let _ = stream.shutdown(Shutdown::Both);
            }
        }
    }

    /// Signals all workers to stop, shuts down active loopback sockets, and joins both threads.
    pub fn shutdown(&mut self) {
        self.request_stop();
        for handle in self.workers.drain(..) {
            let _ = handle.join();
        }
    }

    /// Non-blocking shutdown safe to call on the 60 Hz UI thread: signals stop immediately and
    /// retires thread joins on a detached cleanup thread so the UI never stalls on connect timeout.
    pub fn shutdown_async(mut self) {
        self.request_stop();
        let _ = thread::Builder::new().name("dawsu-live-sync-stop".into()).spawn(move || drop(self));
    }
}

impl Drop for LiveSyncClient {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WsError {
    Stopped,
    Io,
    Handshake,
    Protocol,
    FrameTooLarge,
    Closed,
}

type V2PathCache = (Option<String>, Option<String>, Option<String>, Option<std::path::PathBuf>, Option<std::path::PathBuf>);

fn send_and_wake(tx: &mpsc::SyncSender<WsEvent>, wake: Option<&WakeCallback>, ev: WsEvent) {
    if tx.try_send(ev).is_ok()
        && let Some(cb) = wake
    {
        cb();
    }
}

fn run_endpoint_loop(
    port: u16,
    endpoint: Endpoint,
    stop: Arc<AtomicBool>,
    active_slot: Arc<Mutex<Option<TcpStream>>>,
    tx: mpsc::SyncSender<WsEvent>,
    wake: Option<WakeCallback>,
) {
    let mut backoff = INITIAL_BACKOFF;
    let mut path_cache: Option<V2PathCache> = None;
    while !stop.load(Ordering::Acquire) {
        match connect_loopback_ws(port, endpoint.path(), &stop) {
            Ok((mut reader, mut writer)) => {
                backoff = INITIAL_BACKOFF;
                if let Ok(clone) = writer.try_clone()
                    && let Ok(mut guard) = active_slot.lock()
                {
                    *guard = Some(clone);
                }
                send_and_wake(&tx, wake.as_ref(), WsEvent::Connected { endpoint });

                while !stop.load(Ordering::Acquire) {
                    match read_next_text_message(&mut reader, &mut writer, &stop) {
                        Ok(text) => {
                            let received_at = Instant::now();
                            dispatch_payload(endpoint, &text, received_at, &tx, wake.as_ref(), &mut path_cache);
                        }
                        Err(_) => break,
                    }
                }

                if let Ok(mut guard) = active_slot.lock()
                    && let Some(stream) = guard.take()
                {
                    let _ = stream.shutdown(Shutdown::Both);
                }
                send_and_wake(&tx, wake.as_ref(), WsEvent::Disconnected { endpoint });
            }
            Err(WsError::Stopped) => break,
            Err(_) => {}
        }

        if stop.load(Ordering::Acquire) {
            break;
        }
        sleep_interruptible(backoff, &stop);
        backoff = (backoff * 2).min(MAX_BACKOFF);
    }
}

fn dispatch_payload(
    endpoint: Endpoint,
    text: &str,
    received_at: Instant,
    tx: &mpsc::SyncSender<WsEvent>,
    wake: Option<&WakeCallback>,
    path_cache: &mut Option<V2PathCache>,
) {
    match endpoint {
        Endpoint::V2 => {
            if let Ok(mut snapshot) = parse_v2_json(text) {
                let (resolved_path, resolved_exe) = match path_cache.as_ref() {
                    Some((g, s, b, rp, re)) if *g == snapshot.game_folder && *s == snapshot.songs_folder && *b == snapshot.beatmap_file => {
                        (rp.clone(), re.clone())
                    }
                    _ => {
                        let rp = snapshot.resolved_beatmap_path();
                        let re = snapshot.resolve_osu_stable_exe();
                        *path_cache =
                            Some((snapshot.game_folder.clone(), snapshot.songs_folder.clone(), snapshot.beatmap_file.clone(), rp.clone(), re.clone()));
                        (rp, re)
                    }
                };
                snapshot.resolved_path = resolved_path;
                snapshot.resolved_osu_exe = resolved_exe;
                send_and_wake(tx, wake, WsEvent::V2Snapshot { snapshot: Box::new(snapshot), received_at });
            } else if let Ok(delta) = serde_json::from_str::<ExternalHitDelta>(text) {
                send_and_wake(tx, wake, WsEvent::ExternalDelta { delta, received_at });
            }
        }
        Endpoint::Precise => {
            if let Ok(current_time_ms) = parse_precise_json(text) {
                send_and_wake(tx, wake, WsEvent::PreciseTick { current_time_ms, received_at });
            }
        }
    }
}

fn sleep_interruptible(duration: Duration, stop: &AtomicBool) {
    let mut remaining = duration;
    while !remaining.is_zero() && !stop.load(Ordering::Acquire) {
        let step = remaining.min(BACKOFF_SLICE);
        thread::sleep(step);
        remaining = remaining.saturating_sub(step);
    }
}

fn connect_loopback_ws(port: u16, path: &str, stop: &AtomicBool) -> Result<(BufReader<TcpStream>, TcpStream), WsError> {
    if stop.load(Ordering::Acquire) {
        return Err(WsError::Stopped);
    }
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let stream = TcpStream::connect_timeout(&addr, CONNECT_TIMEOUT).map_err(|_| WsError::Io)?;
    stream.set_read_timeout(Some(READ_TIMEOUT)).map_err(|_| WsError::Io)?;
    stream.set_write_timeout(Some(WRITE_TIMEOUT)).map_err(|_| WsError::Io)?;
    let _ = stream.set_nodelay(true);

    let mut writer = stream.try_clone().map_err(|_| WsError::Io)?;
    let mut reader = BufReader::new(stream);

    let key = make_ws_key();
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    writer.write_all(request.as_bytes()).map_err(|_| WsError::Io)?;
    writer.flush().map_err(|_| WsError::Io)?;

    verify_handshake_response(&mut reader, &key, stop)?;
    Ok((reader, writer))
}

fn verify_handshake_response<R: BufRead>(reader: &mut R, key: &str, stop: &AtomicBool) -> Result<(), WsError> {
    let mut total_bytes = 0usize;
    let status_line = read_http_line(reader, &mut total_bytes, stop)?;
    let mut parts = status_line.split_whitespace();
    let proto = parts.next().unwrap_or("");
    let code = parts.next().unwrap_or("");
    if !proto.eq_ignore_ascii_case("HTTP/1.1") || code != "101" {
        return Err(WsError::Handshake);
    }

    let expected_accept = compute_ws_accept(key);
    let mut accept_ok = false;

    for _ in 0..MAX_HEADER_LINES {
        let line = read_http_line(reader, &mut total_bytes, stop)?;
        if line.is_empty() {
            return if accept_ok { Ok(()) } else { Err(WsError::Handshake) };
        }
        if let Some((name, value)) = line.split_once(':')
            && name.trim().eq_ignore_ascii_case("Sec-WebSocket-Accept")
            && value.trim() == expected_accept
        {
            accept_ok = true;
        }
    }

    Err(WsError::Handshake)
}

fn read_http_line<R: BufRead>(reader: &mut R, total_bytes: &mut usize, stop: &AtomicBool) -> Result<String, WsError> {
    let mut line = Vec::new();
    loop {
        if stop.load(Ordering::Acquire) {
            return Err(WsError::Stopped);
        }
        match reader.fill_buf() {
            Ok([]) => return Err(WsError::Closed),
            Ok(avail) => {
                let (take, found_nl) = match avail.iter().position(|&b| b == b'\n') {
                    Some(pos) => (pos + 1, true),
                    None => (avail.len(), false),
                };
                *total_bytes = total_bytes.saturating_add(take);
                if *total_bytes > MAX_HEADER_BYTES {
                    return Err(WsError::Handshake);
                }
                line.extend_from_slice(&avail[..take]);
                reader.consume(take);
                if found_nl {
                    while matches!(line.last(), Some(b'\n' | b'\r')) {
                        line.pop();
                    }
                    return String::from_utf8(line).map_err(|_| WsError::Handshake);
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => continue,
            Err(_) => return Err(WsError::Io),
        }
    }
}

fn read_exact_interruptible<R: Read>(reader: &mut R, buf: &mut [u8], stop: &AtomicBool) -> Result<(), WsError> {
    let mut filled = 0usize;
    while filled < buf.len() {
        if stop.load(Ordering::Acquire) {
            return Err(WsError::Stopped);
        }
        match reader.read(&mut buf[filled..]) {
            Ok(0) => return Err(WsError::Closed),
            Ok(n) => filled += n,
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => continue,
            Err(_) => return Err(WsError::Io),
        }
    }
    Ok(())
}

fn read_next_text_message<R: Read, W: Write>(reader: &mut R, writer: &mut W, stop: &AtomicBool) -> Result<String, WsError> {
    let mut frag_buf: Option<Vec<u8>> = None;

    loop {
        let mut header = [0u8; 2];
        read_exact_interruptible(reader, &mut header, stop)?;

        let fin = (header[0] & 0x80) != 0;
        let opcode = header[0] & 0x0f;
        let masked = (header[1] & 0x80) != 0;
        let len7 = header[1] & 0x7f;

        let payload_len: usize = match len7 {
            0..=125 => usize::from(len7),
            126 => {
                let mut ext = [0u8; 2];
                read_exact_interruptible(reader, &mut ext, stop)?;
                usize::from(u16::from_be_bytes(ext))
            }
            127 => {
                let mut ext = [0u8; 8];
                read_exact_interruptible(reader, &mut ext, stop)?;
                let raw = u64::from_be_bytes(ext);
                if (raw & (1u64 << 63)) != 0 || raw > MAX_FRAME_BYTES as u64 {
                    return Err(WsError::FrameTooLarge);
                }
                raw as usize
            }
            _ => unreachable!(),
        };

        if payload_len > MAX_FRAME_BYTES {
            return Err(WsError::FrameTooLarge);
        }
        if opcode >= 0x8 && (!fin || payload_len > 125) {
            return Err(WsError::Protocol);
        }

        let mask = if masked {
            let mut m = [0u8; 4];
            read_exact_interruptible(reader, &mut m, stop)?;
            Some(m)
        } else {
            None
        };

        let mut payload = vec![0u8; payload_len];
        if payload_len > 0 {
            read_exact_interruptible(reader, &mut payload, stop)?;
        }
        if let Some(m) = mask {
            for (idx, byte) in payload.iter_mut().enumerate() {
                *byte ^= m[idx & 3];
            }
        }

        match opcode {
            // Ping -> reply with masked Pong echoing the payload (RFC 6455 §5.5.2).
            0x9 => {
                send_masked_frame(writer, 0xA, &payload)?;
            }
            // Pong -> ignore.
            0xA => {}
            // Close -> send best-effort masked Close and report closure.
            0x8 => {
                let _ = send_masked_frame(writer, 0x8, &[]);
                return Err(WsError::Closed);
            }
            // Text frame.
            0x1 => {
                if frag_buf.is_some() {
                    return Err(WsError::Protocol);
                }
                if fin {
                    return String::from_utf8(payload).map_err(|_| WsError::Protocol);
                }
                frag_buf = Some(payload);
            }
            // Continuation frame.
            0x0 => {
                let Some(acc) = frag_buf.as_mut() else {
                    return Err(WsError::Protocol);
                };
                if acc.len().saturating_add(payload.len()) > MAX_FRAME_BYTES {
                    return Err(WsError::FrameTooLarge);
                }
                acc.extend_from_slice(&payload);
                if fin {
                    let completed = frag_buf.take().unwrap_or_default();
                    return String::from_utf8(completed).map_err(|_| WsError::Protocol);
                }
            }
            // Binary frame -> ignored by tosu text protocol.
            0x2 => {}
            _ => {
                return Err(WsError::Protocol);
            }
        }
    }
}

/// Writes a single RFC 6455 client->server frame with FIN=1 and MASK=1 (§5.1).
fn send_masked_frame<W: Write>(writer: &mut W, opcode: u8, payload: &[u8]) -> Result<(), WsError> {
    let mut frame = Vec::with_capacity(payload.len() + 14);
    frame.push(0x80 | (opcode & 0x0f));
    let len = payload.len();
    if len <= 125 {
        frame.push(0x80 | (len as u8));
    } else if len <= usize::from(u16::MAX) {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(len as u64).to_be_bytes());
    }
    let mask = next_mask_key();
    frame.extend_from_slice(&mask);
    for (idx, &byte) in payload.iter().enumerate() {
        frame.push(byte ^ mask[idx & 3]);
    }
    writer.write_all(&frame).map_err(|_| WsError::Io)?;
    writer.flush().map_err(|_| WsError::Io)
}

fn next_mask_key() -> [u8; 4] {
    let seq = NONCE_SEQ.fetch_add(1, Ordering::Relaxed);
    let mix = seq.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (std::process::id() as u64);
    let bytes = mix.to_le_bytes();
    [bytes[0] ^ bytes[4], bytes[1] ^ bytes[5], bytes[2] ^ bytes[6], bytes[3] ^ bytes[7]]
}

fn make_ws_key() -> String {
    let mut raw = [0u8; 16];
    let a = next_mask_key();
    let b = next_mask_key();
    let c = next_mask_key();
    let d = next_mask_key();
    raw[0..4].copy_from_slice(&a);
    raw[4..8].copy_from_slice(&b);
    raw[8..12].copy_from_slice(&c);
    raw[12..16].copy_from_slice(&d);
    base64_encode(&raw)
}

/// Computes `Sec-WebSocket-Accept = Base64(SHA-1(key + WS_GUID))` per RFC 6455 §1.3.
fn compute_ws_accept(key: &str) -> String {
    let mut combined = Vec::with_capacity(key.len() + WS_GUID.len());
    combined.extend_from_slice(key.as_bytes());
    combined.extend_from_slice(WS_GUID.as_bytes());
    base64_encode(&sha1(&combined))
}

/// RFC 3174 SHA-1 used solely for RFC 6455 `Sec-WebSocket-Accept` handshake verification.
fn sha1(bytes: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x6745_2301, 0xEFCD_AB89, 0x98BA_DCFE, 0x1032_5476, 0xC3D2_E1F0];
    let bit_len = (bytes.len() as u64).wrapping_mul(8);
    let mut msg = Vec::with_capacity(bytes.len() + 72);
    msg.extend_from_slice(bytes);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for block in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 80];
        for (dst, chunk) in w.iter_mut().take(16).zip(block.as_chunks::<4>().0) {
            *dst = u32::from_be_bytes(*chunk);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A82_7999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC),
                _ => (b ^ c ^ d, 0xCA62_C1D6u32),
            };
            let temp = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e]) {
            *slot = slot.wrapping_add(delta);
        }
    }

    let mut out = [0u8; 20];
    for (dst, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        *dst = word.to_be_bytes();
    }
    out
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = usize::from(chunk[0]);
        let b1 = usize::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = usize::from(chunk.get(2).copied().unwrap_or(0));
        out.push(TABLE[b0 >> 2] as char);
        out.push(TABLE[((b0 & 0x03) << 4) | (b1 >> 4)] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((b1 & 0x0f) << 2) | (b2 >> 6)] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[b2 & 0x3f] as char);
        } else {
            out.push('=');
        }
    }
    out
}

#[cfg(test)]
mod tests {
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
    fn rfc6455_accept_vector_matches_spec() {
        assert_eq!(compute_ws_accept("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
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
    fn rejects_bad_accept_header_and_oversize_frame() {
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

        let client = LiveSyncClient::start(port);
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
}
