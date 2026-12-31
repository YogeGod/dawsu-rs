//! Behavioral reference: Mapset Verifier 7a4c18d by Naxesss and Mapset Verifier contributors (GPL-3.0).
//! Local Mapset Verifier adapter. Keeps HTTP and MV's wire schema out of application.
use serde_json::{Value, json};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{SocketAddr, TcpStream},
    path::Path,
    time::{Duration, Instant},
};
#[derive(Debug)]
pub struct Row {
    pub category: String,
    pub level: String,
    pub message: String,
    pub time_ms: Option<u64>,
    pub general: bool,
}
impl Row {
    pub fn seek(&self, version: &str) -> Option<u64> {
        self.time_ms.filter(|_| !self.general && !version.is_empty() && self.category == version)
    }
}
#[derive(Debug, Default)]
pub struct Report {
    pub rows: Vec<Row>,
    pub counts: [usize; 4],
}
#[derive(Debug)]
pub enum Outcome {
    Offline,
    Failed(String),
    Ready(Report),
}
fn timestamp(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    for (i, &c) in b.iter().enumerate() {
        if !c.is_ascii_digit() || i > 0 && b[i - 1].is_ascii_digit() {
            continue;
        }
        let n = b[i..].iter().take_while(|d| d.is_ascii_digit()).count();
        let Some([b':', a, d, b':', x, y, z]) = b.get(i + n..i + n + 7) else { continue };
        if ![a, d, x, y, z].iter().all(|v| v.is_ascii_digit()) || *a > b'5' || b.get(i + n + 7).is_some_and(u8::is_ascii_digit) {
            continue;
        }
        let minutes = std::str::from_utf8(&b[i..i + n]).ok()?.parse::<u64>().ok()?;
        return minutes.checked_mul(60000)?.checked_add(
            u64::from(a - b'0') * 10000 + u64::from(d - b'0') * 1000 + u64::from(x - b'0') * 100 + u64::from(y - b'0') * 10 + u64::from(z - b'0'),
        );
    }
    None
}
fn parse(bytes: &[u8]) -> Result<Report, String> {
    let v: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let mut report = Report::default();
    let bad = "Incomplete Mapset Verifier report";
    let diffs = v["difficulties"].as_array().ok_or(bad)?;
    for (i, cat) in std::iter::once(&v["general"]).chain(diffs).enumerate() {
        let name = cat["category"].as_str().unwrap_or("General");
        for r in cat["checkResults"].as_array().ok_or(bad)? {
            let level = r["level"].as_str().ok_or(bad)?;
            if let Some(j) = ["Problem", "Warning", "Minor", "Error"].iter().position(|l| *l == level) {
                report.counts[j] += 1
            }
            let message = r["message"].as_str().ok_or(bad)?;
            report.rows.push(Row { category: name.into(), level: level.into(), message: message.into(), time_ms: timestamp(message), general: i == 0 });
        }
    }
    Ok(report)
}
const CAP: usize = 16 * 1024 * 1024;
struct Connection(TcpStream, Instant);
impl Connection {
    fn left(&self) -> io::Result<Duration> {
        remaining(self.1)
    }
}
impl Read for Connection {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.set_read_timeout(Some(self.left()?))?;
        self.0.read(buf)
    }
}
fn line(r: &mut impl BufRead) -> io::Result<String> {
    let mut s = String::new();
    r.take(8192).read_line(&mut s)?;
    if !s.ends_with("\r\n") {
        return Err(io::ErrorKind::InvalidData.into());
    }
    s.truncate(s.len() - 2);
    Ok(s)
}
fn body(mut r: impl BufRead) -> io::Result<Vec<u8>> {
    let status = line(&mut r)?;
    if !matches!(status.split_whitespace().nth(1), Some("200" | "204")) {
        return Err(io::Error::other(format!("MV returned {status}")));
    }
    let mut len = None;
    let mut chunk = false;
    let mut remaining = 65536usize;
    loop {
        let s = line(&mut r)?;
        if s.is_empty() {
            break;
        }
        remaining = remaining.checked_sub(s.len() + 2).ok_or(io::ErrorKind::InvalidData)?;
        let (key, val) = s.split_once(':').ok_or(io::ErrorKind::InvalidData)?;
        if key.eq_ignore_ascii_case("content-length") {
            len = Some(val.trim().parse::<usize>().map_err(io::Error::other)?)
        }
        if key.eq_ignore_ascii_case("transfer-encoding") {
            chunk = val.trim().eq_ignore_ascii_case("chunked");
            if !chunk {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
    }
    let mut out = vec![];
    loop {
        let n = if chunk {
            usize::from_str_radix(line(&mut r)?.split(';').next().unwrap().trim(), 16).map_err(io::Error::other)?
        } else if let Some(n) = len {
            n
        } else {
            r.take(CAP as u64 + 1).read_to_end(&mut out)?;
            if out.len() > CAP {
                return Err(io::ErrorKind::InvalidData.into());
            }
            break;
        };
        if n > CAP - out.len() {
            return Err(io::Error::other("MV report exceeds 16 MiB"));
        }
        if n == 0 {
            break;
        }
        let start = out.len();
        out.resize(start + n, 0);
        r.read_exact(&mut out[start..])?;
        if !chunk {
            break;
        }
        if !line(&mut r)?.is_empty() {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    Ok(out)
}
fn remaining(deadline: Instant) -> io::Result<Duration> {
    deadline.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()).ok_or(io::ErrorKind::TimedOut.into())
}
fn request(addr: SocketAddr, data: Option<String>, deadline: Instant) -> io::Result<Vec<u8>> {
    let mut c = Connection(TcpStream::connect_timeout(&addr, remaining(deadline)?.min(Duration::from_secs(2)))?, deadline);
    let method = if data.is_some() { "POST /beatmap/runChecks" } else { "GET /health" };
    let data = data.unwrap_or_default();
    let wire =
        format!("{method} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{data}", data.len());
    let mut buf = wire.as_bytes();
    while !buf.is_empty() {
        c.0.set_write_timeout(Some(c.left()?))?;
        let n = c.0.write(buf)?;
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        buf = &buf[n..]
    }
    body(BufReader::new(c))
}
pub fn verify(folder: &Path, addr: SocketAddr) -> Outcome {
    if !addr.ip().is_loopback() {
        return Outcome::Failed("Only local connections are supported".into());
    }
    let start = Instant::now();
    if request(addr, None, start + Duration::from_secs(3)).is_err() {
        return Outcome::Offline;
    }
    let Some(folder) = folder.to_str() else { return Outcome::Failed("Invalid folder name".into()) };
    let data = json!({"Folder":folder,"IncludeCheckRunDelta":false,"CreateSnapshot":false,"IncludeCheckTimings":false});
    match request(addr, Some(data.to_string()), start + Duration::from_secs(150)).map_err(|e| e.to_string()).and_then(|b| parse(&b)) {
        Ok(r) => Outcome::Ready(r),
        Err(e) => Outcome::Failed(e),
    }
}
#[cfg(test)]
#[path = "../../../tests/crates/dawsu-mv-client/unit/lib.rs"]
mod tests;
