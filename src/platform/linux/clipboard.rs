//! The Linux clipboard, built in (no wl-copy needed).
//!
//! A Wayland clipboard entry lives only as long as some process serves it, so each copy
//! starts a copy of snapmark (`--serve-clipboard MIME`) that offers the data until
//! something else is copied, like wl-copy does. If the compositor lacks the
//! data-control protocol that this needs, wl-copy is used instead when it is installed.

use std::io::Write;
use std::process::{Command, Stdio};

fn serve(mime: &str, data: &[u8]) -> std::io::Result<()> {
    let spawn = |cmd: &mut Command| -> std::io::Result<()> {
        let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn()?;
        child.stdin.take().unwrap().write_all(data)?;
        // The server reports "ready" (or an error) on stderr once it owns the clipboard.
        let mut err = child.stderr.take().unwrap();
        let mut line = Vec::new();
        let mut byte = [0u8; 1];
        while let Ok(1) = std::io::Read::read(&mut err, &mut byte) {
            if byte[0] == b'\n' {
                break;
            }
            line.push(byte[0]);
        }
        let line = String::from_utf8_lossy(&line).into_owned();
        if line == "ready" {
            return Ok(());
        }
        let _ = child.wait();
        Err(std::io::Error::other(if line.is_empty() { "clipboard server exited".into() } else { line }))
    };
    let exe = std::env::current_exe()?;
    let mut server = Command::new(exe);
    server.args(["--serve-clipboard", mime]);
    // Own session and process group: the server must outlive snapmark and whatever
    // launched it (a shortcut daemon or terminal that closes or kills its group).
    // SAFETY: setsid is async-signal-safe and touches nothing in the parent.
    unsafe {
        use std::os::unix::process::CommandExt;
        server.pre_exec(|| rustix::process::setsid().map(|_| ()).map_err(std::io::Error::from));
    }
    match spawn(&mut server) {
        Ok(()) => Ok(()),
        Err(e) => {
            let mut wl = Command::new("wl-copy");
            if mime.starts_with("text/") {
                wl.arg("-n")
            } else {
                wl.args(["--type", mime])
            };
            let mut child = wl.stdin(Stdio::piped()).spawn().map_err(|_| e)?;
            child.stdin.take().unwrap().write_all(data)?;
            let status = child.wait()?;
            if status.success() { Ok(()) } else { Err(std::io::Error::other(format!("wl-copy exited with {status}"))) }
        }
    }
}

/// `snapmark --serve-clipboard MIME`: reads the data on stdin and serves it as the
/// clipboard until another app takes it over. Prints "ready" or an error on stderr.
pub fn serve_clipboard(mime: &str) {
    use std::io::Read;
    use wl_clipboard_rs::copy::{MimeType, Options, ServeRequests, Source};
    let mut data = Vec::new();
    if let Err(e) = std::io::stdin().read_to_end(&mut data) {
        eprintln!("{e}");
        return;
    }
    let mime = if mime.starts_with("text/") { MimeType::Text } else { MimeType::Specific(mime.to_string()) };
    let mut opts = Options::new();
    opts.serve_requests(ServeRequests::Unlimited).foreground(true);
    let prepared = match opts.prepare_copy(Source::Bytes(data.into_boxed_slice()), mime) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return;
        }
    };
    eprintln!("ready");
    // snapmark stops reading stderr after "ready"; later writes would just fail quietly.
    let _ = prepared.serve();
}

pub fn copy_png(png: &[u8]) -> std::io::Result<()> {
    serve("image/png", png)
}

pub fn copy_text(text: &str) -> std::io::Result<()> {
    serve("text/plain;charset=utf-8", text.as_bytes())
}

/// The clipboard's plain text, if any.
pub fn paste_text() -> Option<String> {
    use std::io::Read;
    use std::sync::mpsc;
    use std::time::Duration;
    use wl_clipboard_rs::paste::{ClipboardType, MimeType, Seat, get_contents};
    // The owning app writes the text through a pipe; one that hangs must not freeze the
    // editor, so read on a worker and give up after half a second.
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let read = || {
            let (pipe, _) = get_contents(ClipboardType::Regular, Seat::Unspecified, MimeType::Text).ok()?;
            let mut bytes = Vec::new();
            pipe.take(crate::MAX_PASTE as u64 * 4).read_to_end(&mut bytes).ok()?;
            Some(String::from_utf8_lossy(&bytes).into_owned())
        };
        let _ = tx.send(read());
    });
    rx.recv_timeout(Duration::from_millis(500)).ok().flatten()
}
