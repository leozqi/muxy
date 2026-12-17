#![allow(clippy::unwrap_used, clippy::expect_used, clippy::float_cmp)]

use muxy_app_core::{AppState, Direction, ServerId, backup, settings::Settings};

#[test]
fn portable_restore_clears_sessions_and_queues_projects_before_catalog_reconciliation() {
    let directory = tempfile::tempdir().unwrap();
    let mut state = AppState::bootstrap().unwrap();
    let project = state
        .add_project(ServerId::local(), directory.path().into())
        .unwrap();
    state.open_terminal_tab(project).unwrap();
    let pane = state.project(project).unwrap().tabs[0].panes[0].id;
    state.split_pane(pane, Direction::Right).unwrap();
    state
        .set_pane_session(pane, muxy_protocol::SessionId::new(42))
        .unwrap();
    let portable = state.configuration_backup();
    assert!(portable.session_references(ServerId::local()).is_empty());
    assert!(portable.project_intents(ServerId::local()).is_empty());
    let current = AppState::bootstrap().unwrap();
    let mut restored = portable.restore_configuration(&current).unwrap();
    assert_ne!(restored.project(project).unwrap().tabs[0].panes[0].id, pane);
    let creates = restored
        .project_intents(ServerId::local())
        .iter()
        .filter(|intent| matches!(intent.mutation, muxy_protocol::ProjectMutation::Create(_)))
        .count();
    assert_eq!(creates, 1);
    assert_eq!(restored.project(project).unwrap().tabs[0].panes.len(), 2);
    restored
        .apply_catalog(
            ServerId::local(),
            &muxy_protocol::CatalogPage {
                server: muxy_protocol::ServerIdentity::new(),
                revision: 0,
                home_directory: muxy_protocol::ServerPath::from(std::env::temp_dir()),
                projects: Vec::new(),
                next: None,
            },
        )
        .unwrap();
    assert!(restored.project(project).is_some());
}

#[test]
fn matching_project_directories_keep_local_identity_and_remap_project_preferences() {
    let directory = tempfile::tempdir().unwrap();
    let mut current = AppState::bootstrap().unwrap();
    let current_home = current.ensure_home_project(ServerId::local()).unwrap();
    let current_id = current
        .add_project(ServerId::local(), directory.path().into())
        .unwrap();
    let mut backup = AppState::bootstrap().unwrap();
    let backup_home = backup.ensure_home_project(ServerId::local()).unwrap();
    let backup_id = backup
        .add_project(ServerId::local(), directory.path().into())
        .unwrap();
    backup.open_terminal_tab(backup_id).unwrap();
    let tab = backup.open_terminal_tab(backup_id).unwrap();
    let state = backup.restore_configuration(&current).unwrap();
    assert_eq!(state.projects().len(), 2);
    assert!(state.project(backup_id).is_none());
    assert_eq!(state.project(current_id).unwrap().tabs.len(), 2);
    assert_ne!(state.window().selected_tab[&current_id], tab);
    assert_eq!(
        state.window().selected_tab[&current_id],
        state.project(current_id).unwrap().tabs[1].id
    );
    let mut settings = Settings::default();
    settings.appearance.hidden_worktrees.insert(backup_id);
    settings.appearance.project_recent = vec![backup_id, backup_home];
    settings
        .ai
        .project_pr_prompts
        .insert(backup_id.to_string(), "Instructions".into());
    let source = backup::remap_settings(
        &backup::settings_source(&settings).unwrap(),
        &backup,
        &state,
    )
    .unwrap();
    let settings: Settings = toml::from_str(&source).unwrap();
    assert!(settings.appearance.hidden_worktrees.contains(&current_id));
    assert_eq!(
        settings.appearance.project_recent,
        [current_id, current_home]
    );
    assert_eq!(
        settings.ai.project_pr_prompts[&current_id.to_string()],
        "Instructions"
    );
}

#[test]
fn a_marked_home_follows_the_destination_account_but_an_ordinary_project_does_not() {
    let folder = tempfile::tempdir().unwrap();
    let mut source = AppState::bootstrap().unwrap();
    let old = source
        .add_project(ServerId::local(), folder.path().into())
        .unwrap();
    source.rename_project(old, "Personal").unwrap();
    source.open_terminal_tab(old).unwrap();
    let mut json = serde_json::to_value(source.configuration_backup()).unwrap();
    json["projects"][0]["home"] = true.into();
    let backup: AppState = serde_json::from_value(json).unwrap();
    let mut current = AppState::bootstrap().unwrap();
    let home = current.ensure_home_project(ServerId::local()).unwrap();
    for present in [true, false] {
        if !present {
            std::fs::remove_dir(folder.path()).unwrap();
            assert!(source.check_restore_directories(&current).is_err());
        }
        backup.check_restore_directories(&current).unwrap();
        for restored in [
            backup.restore_configuration(&current).unwrap(),
            backup.merge_configuration(&current).unwrap(),
        ] {
            assert_eq!(restored.projects().len(), 1);
            assert_eq!(restored.project(home).unwrap().tabs.len(), 1);
            assert!(!restored.server_requires_project(home));
        }
    }
    let empty = AppState::bootstrap().unwrap();
    let restored = backup.restore_configuration(&empty).unwrap();
    assert_eq!(
        restored.home_project(ServerId::local()).unwrap().tabs.len(),
        1
    );
    assert!(!restored.server_requires_project(old));
}

#[test]
fn marked_home_restore_preserves_another_project_in_the_same_folder() {
    let mut current = AppState::bootstrap().unwrap();
    let local = ServerId::local();
    let home = current.ensure_home_project(local).unwrap();
    let mut source = current.clone();
    source.open_terminal_tab(home).unwrap();
    let mut json = serde_json::to_value(source.configuration_backup()).unwrap();
    json["projects"][0]["home"] = true.into();
    let backup: AppState = serde_json::from_value(json).unwrap();
    let duplicate = current
        .add_project(local, current.project(home).unwrap().directory.clone())
        .unwrap();
    current.rename_project(duplicate, "Keep me").unwrap();
    let kept = current.open_terminal_tab(duplicate).unwrap();
    current.move_project(duplicate, 0).unwrap();
    for restored in [
        backup.restore_configuration(&current).unwrap(),
        backup.merge_configuration(&current).unwrap(),
    ] {
        assert_eq!(restored.project(duplicate).unwrap().tabs[0].id, kept);
        assert_eq!(restored.project(home).unwrap().tabs.len(), 1);
    }
}

#[test]
fn restoring_never_replaces_a_remote_project_that_shares_a_local_projects_id() {
    let directory = tempfile::tempdir().unwrap();
    let (remote, remote_home, api) = (
        ServerId::new(),
        muxy_app_core::ProjectId::new(),
        muxy_app_core::ProjectId::new(),
    );
    let descriptor = |id, name: &str| muxy_protocol::ProjectDescriptor {
        id,
        home: false,
        name: name.into(),
        icon: None,
        logo: None,
        color: "#808080".into(),
        directory: muxy_protocol::ServerPath::from(format!("/home/dev/{name}")),
        kind: None,
        parent_id: None,
    };
    let mut current = AppState::bootstrap().unwrap();
    current
        .apply_catalog(
            remote,
            &muxy_protocol::CatalogPage {
                server: muxy_protocol::ServerIdentity::from_u128(2),
                revision: 7,
                home_directory: muxy_protocol::ServerPath::from("/home/dev"),
                projects: vec![descriptor(remote_home, "Home"), descriptor(api, "api")],
                next: None,
            },
        )
        .unwrap();
    current.open_terminal_tab(api).unwrap();

    let mut exported = AppState::bootstrap().unwrap();
    let local = exported
        .add_project(ServerId::local(), directory.path().into())
        .unwrap();
    let source = serde_json::to_string(&exported.configuration_backup())
        .unwrap()
        .replace(&local.to_string(), &api.to_string());
    let imported: AppState = serde_json::from_str(&source).unwrap();

    for restored in [
        imported.restore_configuration(&current).unwrap(),
        imported.merge_configuration(&current).unwrap(),
    ] {
        let kept = restored.project(api).unwrap();
        assert_eq!(kept.server_id, remote);
        assert_eq!(kept.tabs.len(), 1);
        let copies = restored
            .projects()
            .iter()
            .filter(|project| project.server_id.is_local())
            .filter(|project| project.id != api)
            .count();
        assert_eq!(copies, 1);
    }
}
