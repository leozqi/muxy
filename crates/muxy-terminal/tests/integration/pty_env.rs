#![cfg(unix)]

use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::Duration;

use muxy_terminal::pty::{Pty, PtyEvent, PtySize, SpawnRequest};

#[test]
fn removed_variables_are_not_inherited_from_the_servers_own_environment()
-> Result<(), Box<dyn std::error::Error>> {
    let (inherited, value) = ["HOME", "PATH"]
        .into_iter()
        .find_map(|name| std::env::var(name).ok().map(|value| (name, value)))
        .ok_or("the test process has neither a UTF-8 HOME nor PATH")?;
    let program = std::env::var_os("MUXY_TEST_BUSYBOX_BIN")
        .map(|bin| PathBuf::from(bin).join("env"))
        .unwrap_or_else(|| PathBuf::from("/usr/bin/env"));
    let pty = Pty::spawn(SpawnRequest {
        program,
        args: Vec::new(),
        cwd: std::env::temp_dir(),
        env: vec![("MUXY_PTY_KEPT".into(), "1".into())],
        remove: vec![inherited.into()],
        size: PtySize {
            cols: 200,
            rows: 50,
        },
    })?;
    let (sender, receiver) = channel();
    let _reader = pty.start_reader(sender)?;
    let mut output = Vec::new();
    while let Ok(PtyEvent::Output(bytes)) = receiver.recv_timeout(Duration::from_secs(10)) {
        output.extend_from_slice(&bytes);
    }
    let output = String::from_utf8_lossy(&output);
    let inherited_entry = format!("{inherited}={value}");
    assert!(
        output
            .lines()
            .any(|line| line.trim_end() == "MUXY_PTY_KEPT=1"),
        "the child did not receive the explicitly set variable"
    );
    // Other environment variables can contain multiline shell scripts.
    assert!(
        !output.lines().any(|line| line == inherited_entry),
        "the child inherited {inherited}"
    );
    Ok(())
}
