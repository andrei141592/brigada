use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub(crate) fn media_adapter_enabled() -> bool {
    let dir = std::env::var_os("XDG_CONFIG_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::PathBuf::from(h).join(".config")));
    dir.is_some_and(|dir| !dir.join("brigada/player.disabled").exists())
        && std::path::Path::new("/usr/bin/python3").is_file()
}

pub(crate) fn media_adapter() -> Option<super::super::MediaAdapter> {
    let mut child = tokio::process::Command::new("/usr/bin/python3")
        .args([
            "-IBu",
            "-c",
            concat!(
                // An installed player plugin owns playback across clients.
                // Keep the embedded adapter for standalone installations.
                "import os, pathlib, sys\n",
                "plugin = pathlib.Path.home()/'.local/lib/brigada/player-plugin.py'\n",
                "if plugin.is_file(): os.execv(sys.executable, [sys.executable, '-IBu', str(plugin)])\n",
                include_str!("../../../scripts/brigada/ytmd.py"),
                "\n",
                include_str!("../../../scripts/brigada/music.py"),
                "\n",
                include_str!("../../../scripts/brigada/player.py")
            ),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .ok()?;
    let mut input = child.stdin.take()?;
    let mut lines = BufReader::new(child.stdout.take()?).lines();
    let (commands, mut rx) = tokio::sync::mpsc::channel::<String>(8);
    let (tx, updates) = tokio::sync::watch::channel(String::new());
    tokio::spawn(async move {
        loop {
            tokio::select! {
                command=rx.recv()=>{
                    let Some(mut command)=command else {break};
                    command.push('\n');
                    if input.write_all(command.as_bytes()).await.is_err(){break;}
                }
                line=lines.next_line()=>{
                    let Ok(Some(line))=line else {break};
                    if tx.send(line).is_err(){break;}
                }
            }
        }
        drop(input);
        if tokio::time::timeout(std::time::Duration::from_secs(2), child.wait())
            .await
            .is_err()
        {
            let _ = child.kill().await;
        }
    });
    Some(super::super::MediaAdapter { commands, updates })
}
