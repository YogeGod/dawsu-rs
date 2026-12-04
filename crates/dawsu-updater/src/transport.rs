use std::fs;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use crate::CURRENT_VERSION;
use crate::release::require_https;

fn format_curl_error(
    context: &str,
    is_release_check: bool,
    stderr: &str,
    status: std::process::ExitStatus,
) -> String {
    if is_release_check && stderr.contains("404") {
        return "No public release was found (if the repository is still private, automatic update checks will work once it is public).".into();
    }
    if stderr.is_empty() {
        format!("{context} failed (status {status}).")
    } else {
        format!("{context} failed: {stderr}")
    }
}

pub(super) fn build_curl_command(
    timeout_secs: u64,
    max_filesize: u64,
    accept: Option<&str>,
) -> Command {
    let user_agent = format!("dawsu-updater/{CURRENT_VERSION}");
    let mut cmd = Command::new(if cfg!(windows) { "curl.exe" } else { "curl" });
    let timeout = timeout_secs.to_string();
    let max_size = max_filesize.to_string();
    cmd.args([
        "--silent",
        "--show-error",
        "--fail",
        "--location",
        "--max-redirs",
        "5",
        "--max-time",
        &timeout,
        "--max-filesize",
        &max_size,
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "-H",
        &format!("User-Agent: {user_agent}"),
    ]);
    if let Some(accept) = accept {
        cmd.args(["-H", &format!("Accept: {accept}")]);
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Maximum bytes of curl stderr retained for diagnostics (remainder drained to avoid pipe deadlock).
const MAX_CURL_STDERR_BYTES: u64 = 64 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum BoundedRead {
    WithinLimit(Vec<u8>),
    Exceeded,
}

/// Reads at most `max_bytes` from `reader` without unbounded allocation.
pub(super) fn read_bounded<R: Read>(reader: R, max_bytes: u64) -> std::io::Result<BoundedRead> {
    let mut buf = Vec::new();
    reader
        .take(max_bytes.saturating_add(1))
        .read_to_end(&mut buf)?;
    if buf.len() as u64 > max_bytes {
        return Ok(BoundedRead::Exceeded);
    }
    Ok(BoundedRead::WithinLimit(buf))
}

/// Collects stdout/stderr from a piped child while strictly bounding memory to `max_bytes`
/// (+ `MAX_CURL_STDERR_BYTES` for stderr). Kills and reaps the child immediately if stdout
/// exceeds `max_bytes` (even on chunked responses with no `Content-Length`).
pub(super) fn collect_bounded_output(
    mut child: Child,
    context: &str,
    is_release_check: bool,
    max_bytes: u64,
) -> Result<Vec<u8>, String> {
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| format!("Could not capture stdout for {context}."))?;
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| format!("Could not capture stderr for {context}."))?;

    let (stdout_res, stderr_bytes) = std::thread::scope(|scope| {
        let stderr_handle = scope.spawn(move || {
            let mut err_buf = Vec::new();
            let _ = (&mut stderr)
                .take(MAX_CURL_STDERR_BYTES)
                .read_to_end(&mut err_buf);
            let _ = std::io::copy(&mut stderr, &mut std::io::sink());
            err_buf
        });

        let out_res = read_bounded(stdout, max_bytes);
        // stdout was dropped above; if the cap was exceeded or reading failed, kill and reap the
        // child before joining stderr_handle so it cannot block on stdout or hold stderr open.
        if !matches!(out_res, Ok(BoundedRead::WithinLimit(_))) {
            let _ = child.kill();
            let _ = child.wait();
        }
        let err_bytes = stderr_handle.join().unwrap_or_default();
        (out_res, err_bytes)
    });

    let buf = match stdout_res {
        Ok(BoundedRead::WithinLimit(buf)) => buf,
        Ok(BoundedRead::Exceeded) => {
            return Err(format!("{context} response is larger than allowed."));
        }
        Err(e) => {
            return Err(format!("Could not read {context} response ({e})."));
        }
    };

    let status = child
        .wait()
        .map_err(|e| format!("Could not wait for {context} ({e})."))?;
    if !status.success() {
        let stderr_text = String::from_utf8_lossy(&stderr_bytes).trim().to_string();
        return Err(format_curl_error(
            context,
            is_release_check,
            &stderr_text,
            status,
        ));
    }
    Ok(buf)
}

pub(super) fn curl_https_bytes(
    url: &str,
    context: &str,
    is_release_check: bool,
    timeout_secs: u64,
    max_filesize: u64,
    accept: Option<&str>,
) -> Result<Vec<u8>, String> {
    let url = require_https(url, context)?;
    let mut cmd = build_curl_command(timeout_secs, max_filesize, accept);
    cmd.arg("--")
        .arg(&url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let child = cmd
        .spawn()
        .map_err(|e| format!("Could not run HTTPS request ({e})."))?;
    collect_bounded_output(child, context, is_release_check, max_filesize)
}

pub(super) fn curl_https_to_file(
    url: &str,
    dest: &Path,
    context: &str,
    timeout_secs: u64,
    max_filesize: u64,
) -> Result<(), String> {
    let url = require_https(url, context)?;
    let mut cmd = build_curl_command(timeout_secs, max_filesize, None);
    cmd.arg("--output").arg(dest).arg("--").arg(&url);

    let output = cmd
        .output()
        .map_err(|e| format!("Could not run HTTPS download ({e})."))?;

    if !output.status.success() {
        let _ = fs::remove_file(dest);
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format_curl_error(context, false, &stderr, output.status));
    }
    Ok(())
}
