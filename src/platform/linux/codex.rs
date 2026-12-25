use crate::platform::CodexCounts;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::watch;

pub(crate) fn codex_counts() -> Option<watch::Receiver<CodexCounts>> {
    let (tx, rx) = watch::channel(CodexCounts::new());
    let mut child = tokio::process::Command::new("/usr/bin/python3")
        .args([
            "-ISB",
            "-c",
            include_str!("../../../scripts/brigada/codex-context.py"),
        ])
        .arg(crate::session::api_socket_path_for(Some("brigada")))
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut lines = BufReader::new(child.stdout.take()?).lines();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = tx.closed() => break,
                line = lines.next_line() => {
                    let Ok(Some(line)) = line else { break };
                    let Ok(counts) = serde_json::from_str(&line) else { continue };
                    tx.send_if_modified(|old| {
                        if *old == counts {return false;}
                        *old = counts;
                        true
                    });
                }
            }
        }
        let _ = tx.send(CodexCounts::new());
        let _ = child.kill().await;
    });
    Some(rx)
}
