mod archive;
mod mobile;
mod transaction;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::Path;

use muxy_app_core::backup::Result;
use muxy_app_core::settings::{Settings, TerminalSettings};
use muxy_ui::tr;

pub(crate) use mobile::apply_mobile_settings;
pub(crate) use transaction::{apply_pending, cancel_pending, stage};

pub(super) const ROOTS: &[&str] = &[
    "settings.toml",
    "terminal.toml",
    "ghostty.conf",
    "server.toml",
    "mobile-settings.json",
    "desktop-state.json",
    "themes",
];
pub(super) const MAX_BYTES: u64 = 64 * 1024 * 1024;
pub(super) const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
pub(super) const PENDING: &str = "pending-import.muxy";
type Files = BTreeMap<String, Vec<u8>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Restore {
    Complete,
    Partial,
    Merge,
}

pub(crate) struct PreparedImport {
    pub(super) files: Files,
    pub(super) restore: Restore,
    pub(crate) summary: String,
}

pub(crate) fn export(
    profile: &Path,
    destination: &Path,
    state: &muxy_app_core::AppState,
) -> Result<()> {
    let native = profile.join("terminal.toml").try_exists()?;
    let roots: Vec<_> = ROOTS
        .iter()
        .copied()
        .filter(|root| !native || *root != "ghostty.conf")
        .collect();
    let mut files = archive::collect(profile, &roots)?;
    files.insert(
        "desktop-state.json".into(),
        serde_json::to_vec_pretty(&state.configuration_backup())?,
    );
    if !native && profile.join("ghostty.conf").exists() {
        files.insert(
            "ghostty.conf".into(),
            TerminalSettings::backup_source(&profile.join("ghostty.conf"))?.into_bytes(),
        );
    }
    normalize_terminal(&mut files)?;
    files
        .entry("settings.toml".into())
        .or_insert(muxy_app_core::backup::settings_source(&Settings::default())?.into_bytes());
    files.insert(
        mobile::FILE.into(),
        serde_json::to_vec_pretty(&mobile::current(profile)?)?,
    );
    validate(&files)?;
    archive::write(destination, &files, Restore::Complete)
}

pub(crate) fn prepare(profile: &Path, source: &Path) -> Result<PreparedImport> {
    let (mut files, restore) = archive::read(source)?;
    normalize_terminal(&mut files)?;
    validate_effective(profile, &files, restore)?;
    let projects = files
        .get("desktop-state.json")
        .map(|bytes| serde_json::from_slice::<muxy_app_core::AppState>(bytes))
        .transpose()?;
    if let Some(state) = &projects {
        let current = muxy_app_core::store::load(profile.join("desktop-state.json"))?;
        state.check_restore_directories(&current)?;
    }
    let count = projects.as_ref().map_or(0, |state| state.projects().len());
    let summary = if restore == Restore::Merge {
        tr!(
            "Import settings and %lld projects with their layouts on the next launch. Projects you already have keep their details and tabs, and workspaces with the same name are combined. A recovery copy is saved in the profile’s Backups folder.",
            count
        )
    } else {
        tr!(
            "Restore settings and %lld saved projects with their layouts on the next launch. Existing projects are kept; matching projects receive the saved layouts. A recovery copy is saved in the profile’s Backups folder. Restart the server from Settings to apply restored server settings.",
            count
        )
    }
    .to_string();
    Ok(PreparedImport {
        files,
        restore,
        summary,
    })
}

fn validate(files: &Files) -> Result<()> {
    if !files.contains_key("settings.toml") {
        return Err(tr!("The backup does not contain settings.toml")
            .to_string()
            .into());
    }
    let directory = tempfile::tempdir()?;
    archive::materialize(directory.path(), files)?;
    if let Some(source) = files.get("ghostty.conf")
        && std::str::from_utf8(source)?.lines().any(|line| {
            line.split('=')
                .next()
                .is_some_and(|key| key.trim() == "config-file")
        })
    {
        return Err(tr!(
            "Backups must contain resolved Ghostty settings, without config-file references"
        )
        .to_string()
        .into());
    }
    muxy_app_core::backup::validate_configuration(directory.path())?;
    if let Some(state) = files.get("desktop-state.json") {
        let _: muxy_app_core::AppState = serde_json::from_slice(state)?;
    }
    if let Some(source) = files.get(mobile::FILE) {
        mobile::parse(source)?;
    }
    Ok(())
}

fn normalize_terminal(files: &mut Files) -> Result<()> {
    if files.contains_key("terminal.toml") {
        files.remove("ghostty.conf");
        return Ok(());
    }
    if let Some(source) = files.get("ghostty.conf") {
        let terminal = TerminalSettings::from_legacy_source(std::str::from_utf8(source)?)?;
        files.insert(
            "terminal.toml".into(),
            terminal.native_source()?.into_bytes(),
        );
        files.remove("ghostty.conf");
    }
    Ok(())
}

fn validate_effective(profile: &Path, files: &Files, restore: Restore) -> Result<()> {
    if restore == Restore::Complete
        || files.contains_key("terminal.toml")
        || files.contains_key("ghostty.conf")
    {
        return validate(files);
    }
    let mut effective = files.clone();
    let native = profile.join("terminal.toml");
    if native.try_exists()? {
        effective.insert("terminal.toml".into(), archive::read_file(&native)?);
    } else if profile.join("ghostty.conf").try_exists()? {
        effective.insert(
            "ghostty.conf".into(),
            TerminalSettings::backup_source(&profile.join("ghostty.conf"))?.into_bytes(),
        );
    }
    validate(&effective)
}
