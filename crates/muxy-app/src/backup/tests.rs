#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::io::Write;

use muxy_app_core::{AppState, ServerId, settings::Settings};

use super::*;

fn profile() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    Settings::load(&directory.path().join("settings.toml")).unwrap();
    fs::write(directory.path().join("ghostty.conf"), "font-size = 17\n").unwrap();
    directory
}

#[test]
fn backup_round_trip_is_portable_and_restore_waits_for_restart() {
    let source = profile();
    let target = profile();
    let project = tempfile::tempdir().unwrap();
    let mut state = AppState::bootstrap().unwrap();
    let id = state
        .add_project(ServerId::local(), project.path().into())
        .unwrap();
    state.open_terminal_tab(id).unwrap();
    fs::create_dir(source.path().join("themes")).unwrap();
    fs::write(source.path().join("themes/custom"), "background = 111111").unwrap();
    fs::write(source.path().join("identity.pem"), "private identity").unwrap();
    fs::write(
        source.path().join("server.toml"),
        "history_budget_bytes = 1048576\nshell_integration = false\n",
    )
    .unwrap();
    let archive = source.path().join("test.muxy");
    export(source.path(), &archive, &state).unwrap();
    let (files, restore) = archive::read(&archive).unwrap();
    assert_eq!(restore, Restore::Complete);
    assert!(!files.contains_key("identity.pem"));
    let saved: AppState = serde_json::from_slice(&files["desktop-state.json"]).unwrap();
    assert!(saved.project_intents(ServerId::local()).is_empty());
    fs::write(target.path().join("ghostty.conf"), "font-size = 12\n").unwrap();
    let import = prepare(target.path(), &archive).unwrap();
    let reported = import
        .summary
        .split_whitespace()
        .find_map(|part| part.parse::<usize>().ok());
    assert_eq!(reported, Some(saved.projects().len()));
    stage(target.path(), &import).unwrap();
    assert_eq!(
        fs::read_to_string(target.path().join("ghostty.conf")).unwrap(),
        "font-size = 12\n"
    );
    apply_pending(target.path()).unwrap();
    assert_eq!(
        TerminalSettings::load_native(&target.path().join("terminal.toml"))
            .unwrap()
            .font_size
            .to_bits(),
        17.0_f32.to_bits()
    );
    assert!(target.path().join("themes/custom").exists());
    let restored = muxy_app_core::store::load(target.path().join("desktop-state.json")).unwrap();
    assert!(restored.project(id).is_some());
    let creates = restored
        .project_intents(ServerId::local())
        .iter()
        .filter(|intent| matches!(intent.mutation, muxy_protocol::ProjectMutation::Create(_)))
        .count();
    assert_eq!(creates, 1);
    let recovery = fs::read_dir(target.path().join("Backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(
        fs::read_to_string(recovery.join("ghostty.conf")).unwrap(),
        "font-size = 12\n"
    );
    assert!(!target.path().join(PENDING).exists());
    apply_pending(target.path()).unwrap();
}

#[test]
fn invalid_archive_and_cancel_leave_current_configuration_untouched() {
    let directory = profile();
    let archive = directory.path().join("test.muxy");
    export(directory.path(), &archive, &AppState::bootstrap().unwrap()).unwrap();
    stage(
        directory.path(),
        &prepare(directory.path(), &archive).unwrap(),
    )
    .unwrap();
    cancel_pending(directory.path()).unwrap();
    apply_pending(directory.path()).unwrap();
    assert!(!directory.path().join("Backups").exists());
    let (mut files, _) = archive::read(&archive).unwrap();
    files.insert(
        "settings.toml".into(),
        b"[window\ndefault_size = [1200, 800]".to_vec(),
    );
    archive::write(&archive, &files, Restore::Complete).unwrap();
    let before = fs::read(directory.path().join("settings.toml")).unwrap();
    assert!(prepare(directory.path(), &archive).is_err());
    assert_eq!(
        fs::read(directory.path().join("settings.toml")).unwrap(),
        before
    );
}

#[test]
fn traversal_symlinks_missing_manifest_and_unknown_versions_are_rejected() {
    let directory = profile();
    let archive = directory.path().join("unsafe.muxy");
    for name in [
        "../escape",
        "/absolute",
        "themes/../../escape",
        "themes\\escape",
    ] {
        native_archive(&archive, &[name.into()], &[name.into()]);
        assert!(prepare(directory.path(), &archive).is_err(), "{name}");
    }
    let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
    zip.start_file("manifest.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(
        br#"{"schemaVersion":2,"format":"muxy.configuration","files":["settings.toml"]}"#,
    )
    .unwrap();
    zip.add_symlink(
        "settings.toml",
        "/etc/passwd",
        zip::write::SimpleFileOptions::default(),
    )
    .unwrap();
    zip.finish().unwrap();
    assert!(prepare(directory.path(), &archive).is_err());
    let mut zip = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
    zip.start_file("manifest.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(br#"{"schemaVersion":99,"files":[]}"#)
        .unwrap();
    zip.finish().unwrap();
    assert!(prepare(directory.path(), &archive).is_err());
    fs::write(&archive, b"not a ZIP").unwrap();
    assert!(prepare(directory.path(), &archive).is_err());
    #[cfg(unix)]
    std::os::unix::fs::symlink("/etc/passwd", directory.path().join("themes")).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(r"C:\Windows", directory.path().join("themes")).unwrap();
    assert!(export(directory.path(), &archive, &AppState::bootstrap().unwrap()).is_err());
}

fn native_archive(path: &Path, listed: &[String], entries: &[String]) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("manifest.json", options).unwrap();
    zip.write_all(
        serde_json::json!({"schemaVersion":2,"format":"muxy.configuration","files":listed})
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    for entry in entries {
        zip.start_file(entry.as_str(), options).unwrap();
    }
    zip.finish().unwrap();
}

#[test]
fn manifest_paths_are_checked_once_each() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("backup.muxy");
    let themes: Vec<_> = (0..4000).map(|index| format!("themes/{index}")).collect();
    let mut listed = themes.clone();
    listed.extend(["settings.toml".to_owned(), "themes".to_owned()]);
    let mut entries = themes;
    entries.push("settings.toml".into());
    native_archive(&path, &listed, &entries);
    let (files, _) = archive::read(&path).unwrap();
    assert_eq!(files.len(), 4001);

    native_archive(&path, &["themes".into()], &[]);
    assert!(archive::read(&path).is_err());
    native_archive(&path, &["themes".into()], &["themes/a/b".into()]);
    assert_eq!(archive::read(&path).unwrap().0.len(), 1);

    let repeated = vec!["settings.toml".to_owned(); 3];
    native_archive(&path, &repeated, &["settings.toml".into()]);
    assert_eq!(archive::read(&path).unwrap().0.len(), 1);
}

#[test]
fn manifests_listing_too_many_paths_are_refused() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("backup.muxy");
    let listed = vec!["themes/0".to_owned(); 9000];
    native_archive(&path, &listed, &["themes/0".into()]);
    assert!(archive::read(&path).is_err());
}

#[test]
fn ghostty_includes_are_resolved_and_untrusted_imports_cannot_read_external_files() {
    let directory = profile();
    fs::write(directory.path().join("included.conf"), "font-size = 21\n").unwrap();
    fs::write(
        directory.path().join("ghostty.conf"),
        "font-size = 12\nconfig-file = included.conf\n",
    )
    .unwrap();
    let archive = directory.path().join("test.muxy");
    export(directory.path(), &archive, &AppState::bootstrap().unwrap()).unwrap();
    let (mut files, _) = archive::read(&archive).unwrap();
    let source = String::from_utf8_lossy(&files["terminal.toml"]);
    assert!(!source.contains("config-file"));
    assert_eq!(
        TerminalSettings::from_native_source(&source)
            .unwrap()
            .font_size
            .to_bits(),
        21.0_f32.to_bits()
    );
    files.remove("terminal.toml");
    files.insert("ghostty.conf".into(), b"config-file = /etc/passwd".to_vec());
    archive::write(&archive, &files, Restore::Complete).unwrap();
    assert!(prepare(directory.path(), &archive).is_err());
}

#[test]
fn recovery_archive_resolves_includes_and_keeps_original_files_for_rollback() {
    let source = profile();
    let target = profile();
    let original = "font-size = 12\nconfig-file = included.conf\n";
    fs::write(target.path().join("ghostty.conf"), original).unwrap();
    fs::write(target.path().join("included.conf"), "font-size = 21\n").unwrap();
    let archive = source.path().join("test.muxy");
    export(source.path(), &archive, &AppState::bootstrap().unwrap()).unwrap();
    stage(target.path(), &prepare(target.path(), &archive).unwrap()).unwrap();
    assert!(apply_pending(target.path()).unwrap().is_none());
    let recovery = fs::read_dir(target.path().join("Backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(
        fs::read_to_string(recovery.join("ghostty.conf")).unwrap(),
        original
    );
    fs::remove_file(target.path().join("included.conf")).unwrap();
    let import = prepare(target.path(), &recovery.join("recovery.muxy")).unwrap();
    stage(target.path(), &import).unwrap();
    assert!(apply_pending(target.path()).unwrap().is_none());
    let terminal = TerminalSettings::load_native(&target.path().join("terminal.toml")).unwrap();
    assert_eq!(terminal.font_size.to_bits(), 21.0_f32.to_bits());
}

#[test]
fn interrupted_restore_recovers_original_files_before_loading_the_profile() {
    let directory = profile();
    let recovery = directory.path().join("Backups/pre-import-test");
    fs::create_dir_all(&recovery).unwrap();
    fs::write(recovery.join("ghostty.conf"), "font-size = 17\n").unwrap();
    fs::write(recovery.join("roots.json"), r#"["ghostty.conf","themes"]"#).unwrap();
    fs::write(
        directory.path().join("restore-in-progress.json"),
        serde_json::to_vec(&recovery).unwrap(),
    )
    .unwrap();
    fs::write(directory.path().join("ghostty.conf"), "font-size = 23\n").unwrap();
    fs::create_dir(directory.path().join("themes")).unwrap();
    fs::write(directory.path().join("themes/partial"), "incomplete").unwrap();
    fs::write(directory.path().join(PENDING), "invalid backup").unwrap();
    let error = apply_pending(directory.path()).unwrap().unwrap();
    assert!(error.contains("Could not restore backup"));
    assert_eq!(
        fs::read_to_string(directory.path().join("ghostty.conf")).unwrap(),
        "font-size = 17\n"
    );
    assert!(!directory.path().join("themes").exists());
    assert!(!directory.path().join("restore-in-progress.json").exists());
    assert!(recovery.join("ghostty.conf").exists());
    cancel_pending(directory.path()).unwrap();
    assert!(apply_pending(directory.path()).unwrap().is_none());
}

#[test]
fn failed_rollback_still_prevents_loading_a_partially_restored_profile() {
    let directory = profile();
    let recovery = directory.path().join("Backups/pre-import-test");
    fs::create_dir_all(&recovery).unwrap();
    fs::write(recovery.join("roots.json"), "invalid journal").unwrap();
    let marker = directory.path().join("restore-in-progress.json");
    fs::write(&marker, serde_json::to_vec(&recovery).unwrap()).unwrap();
    let before = fs::read(directory.path().join("ghostty.conf")).unwrap();
    assert!(apply_pending(directory.path()).is_err());
    assert!(marker.exists());
    assert_eq!(
        fs::read(directory.path().join("ghostty.conf")).unwrap(),
        before
    );
}

#[test]
fn native_backup_ignores_stale_legacy_includes_and_old_backups_replace_native_settings() {
    let source = profile();
    let target = profile();
    let native = source.path().join("terminal.toml");
    let terminal = TerminalSettings::edit_native(&native, |terminal| {
        terminal.set_preference("adjust-cursor-thickness", "2")?;
        terminal.set_preference("background-opacity", "65")
    })
    .unwrap();
    fs::write(
        source.path().join("ghostty.conf"),
        "config-file = missing.conf",
    )
    .unwrap();
    let archive = source.path().join("native.muxy");
    export(source.path(), &archive, &AppState::bootstrap().unwrap()).unwrap();
    let (files, _) = archive::read(&archive).unwrap();
    assert!(!files.contains_key("ghostty.conf"));
    stage(target.path(), &prepare(target.path(), &archive).unwrap()).unwrap();
    assert!(apply_pending(target.path()).unwrap().is_none());
    assert_eq!(
        TerminalSettings::load_native(&target.path().join("terminal.toml")).unwrap(),
        terminal
    );

    let old = source.path().join("old.muxy");
    let files = Files::from([
        (
            "settings.toml".into(),
            fs::read(source.path().join("settings.toml")).unwrap(),
        ),
        (
            "ghostty.conf".into(),
            b"font-size = 24\nkeybind = ctrl+alt+x=text:hello\n".to_vec(),
        ),
    ]);
    archive::write(&old, &files, Restore::Partial).unwrap();
    stage(target.path(), &prepare(target.path(), &old).unwrap()).unwrap();
    assert!(apply_pending(target.path()).unwrap().is_none());
    let restored = TerminalSettings::load_native(&target.path().join("terminal.toml")).unwrap();
    assert_eq!(restored.font_size.to_bits(), 24.0_f32.to_bits());
    assert_eq!(
        restored.keybindings.action(&"ctrl-alt-x".parse().unwrap()),
        Some(&muxy_app_core::settings::TerminalAction::Text(
            b"hello".to_vec()
        ))
    );
}

#[test]
fn partial_terminal_restore_keeps_a_recovery_copy_of_the_previous_preferences() {
    let directory = profile();
    let backup = directory.path().join("partial.muxy");
    archive::write(
        &backup,
        &Files::from([
            ("settings.toml".into(), Vec::new()),
            ("ghostty.conf".into(), b"font-size = 26\n".to_vec()),
        ]),
        Restore::Partial,
    )
    .unwrap();
    let import = prepare(directory.path(), &backup).unwrap();
    stage(directory.path(), &import).unwrap();
    assert!(apply_pending(directory.path()).unwrap().is_none());
    let recovery = fs::read_dir(directory.path().join("Backups"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("recovery.muxy");
    let native = directory.path().join("terminal.toml");
    assert_eq!(
        TerminalSettings::load_native(&native)
            .unwrap()
            .font_size
            .to_bits(),
        26.0_f32.to_bits()
    );
    stage(
        directory.path(),
        &prepare(directory.path(), &recovery).unwrap(),
    )
    .unwrap();
    assert!(apply_pending(directory.path()).unwrap().is_none());
    assert_eq!(
        TerminalSettings::load_native(&native)
            .unwrap()
            .font_size
            .to_bits(),
        17.0_f32.to_bits()
    );
}

#[test]
fn full_restore_resets_omitted_configuration_and_partial_import_keeps_it() {
    let source = profile();
    let target = profile();
    fs::write(
        target.path().join("server.toml"),
        "shell_integration = false\n",
    )
    .unwrap();
    fs::create_dir(target.path().join("themes")).unwrap();
    fs::write(target.path().join("themes/custom"), "background = 111111").unwrap();
    let partial = source.path().join("partial.muxy");
    archive::write(
        &partial,
        &Files::from([(
            "settings.toml".into(),
            b"[quick_terminal]\nwidth = 900\n".to_vec(),
        )]),
        Restore::Partial,
    )
    .unwrap();
    stage(target.path(), &prepare(target.path(), &partial).unwrap()).unwrap();
    apply_pending(target.path()).unwrap();
    assert!(target.path().join("server.toml").exists());
    assert!(target.path().join("themes/custom").exists());
    let archive = source.path().join("test.muxy");
    export(source.path(), &archive, &AppState::bootstrap().unwrap()).unwrap();
    stage(target.path(), &prepare(target.path(), &archive).unwrap()).unwrap();
    apply_pending(target.path()).unwrap();
    for name in ["server.toml", "themes"] {
        assert!(!target.path().join(name).exists(), "{name}");
    }
    assert!(
        fs::read_dir(target.path().join("Backups"))
            .unwrap()
            .any(|entry| entry.unwrap().path().join("themes/custom").exists())
    );
}

#[test]
fn mobile_preferences_exclude_credentials_and_apply_through_the_server() {
    let source = profile();
    let target = profile();
    let raw = br#"{"enabled":true,"port":7420,"certificate":"secret-certificate","private_key":"secret-key","devices":["secret-device"]}"#;
    fs::write(source.path().join("remote.json"), raw).unwrap();
    fs::write(target.path().join("remote.json"), raw).unwrap();
    let archive = source.path().join("test.muxy");
    export(source.path(), &archive, &AppState::bootstrap().unwrap()).unwrap();
    let import = prepare(target.path(), &archive).unwrap();
    assert!(!import.files.contains_key("remote.json"));
    let mobile = &import.files[mobile::FILE];
    assert!(!String::from_utf8_lossy(mobile).contains("secret"));
    stage(target.path(), &import).unwrap();
    apply_pending(target.path()).unwrap();
    assert!(apply_mobile_settings(target.path(), |_| Err("Server unavailable".into())).is_err());
    assert!(target.path().join(mobile::FILE).exists());
    let mut applied = None;
    apply_mobile_settings(target.path(), |settings| {
        applied = Some(settings);
        Ok(())
    })
    .unwrap();
    assert_eq!(
        applied,
        Some(muxy_protocol::RemoteAccessSettings {
            enabled: true,
            port: 7420
        })
    );
    assert!(!target.path().join(mobile::FILE).exists());
    assert_eq!(fs::read(target.path().join("remote.json")).unwrap(), raw);
}
