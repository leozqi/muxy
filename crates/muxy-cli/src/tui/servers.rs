use std::collections::BTreeSet;
use std::{fs, io};

use muxy_client::SshTarget;
use muxy_protocol::ProjectId;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::style::{Modifier, Style};
use ratatui::widgets::{Block, Borders, List, ListItem, ListState};
use serde::Deserialize;

use crate::state::Result;
use crate::worker::{Worker, lock};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    servers: Option<Vec<Server>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Server {
    name: String,
    #[serde(default)]
    local: bool,
    host: Option<String>,
}

type Targets = Vec<(String, Option<SshTarget>)>;

pub(super) fn load() -> Result<Option<Targets>> {
    let path = muxy_core::dirs::extension_workspace()
        .map_err(|error| error.to_string())?
        .with_file_name("cli.toml");
    match fs::read_to_string(&path) {
        Ok(text) => parse(&text).map_err(|error| format!("{}: {error}", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

fn parse(text: &str) -> Result<Option<Targets>> {
    let config: Config = toml::from_str(text).map_err(|error| error.to_string())?;
    let Some(servers) = config.servers else {
        return Ok(None);
    };
    if servers.is_empty() {
        return Err("servers must not be empty".into());
    }
    let mut names = BTreeSet::new();
    let mut destinations = BTreeSet::new();
    servers
        .into_iter()
        .map(|server| {
            let name = server.name.trim().to_owned();
            if name.is_empty() || name.chars().any(char::is_control) || !names.insert(name.clone())
            {
                return Err(format!(
                    "Empty, invalid, or duplicate server name: {name:?}"
                ));
            }
            let host = match (server.local, server.host) {
                (true, None) => None,
                (false, Some(host)) => Some(host.parse::<SshTarget>().map_err(|e| e.to_string())?),
                _ => return Err(format!("{name}: specify either local = true or host")),
            };
            if !destinations.insert(host.as_ref().map(ToString::to_string)) {
                return Err(format!("{name}: duplicate server destination"));
            }
            Ok((name, host))
        })
        .collect::<Result<Targets>>()
        .map(Some)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Choice(usize, ProjectId);

struct Row {
    text: String,
    choice: Choice,
}

#[derive(Default)]
pub(super) struct Picker {
    filter: String,
    selected: Option<Choice>,
    list: ListState,
}

impl Picker {
    fn rows(&self, workers: &[(String, Worker)]) -> Vec<Row> {
        let filter = self.filter.to_lowercase();
        let mut rows = Vec::new();
        for (index, (name, worker)) in workers.iter().enumerate() {
            let shared = lock(&worker.shared);
            let connected = shared
                .client
                .as_ref()
                .is_some_and(muxy_client::Client::is_connected);
            if let Some(catalog) = shared.catalog.as_ref().filter(|_| connected) {
                for entry in crate::projects::tree(catalog) {
                    let project = entry.project;
                    let label = if workers.len() > 1 {
                        crate::ui::project_label(&project.name, name)
                    } else {
                        crate::ui::clean(&project.name)
                    };
                    if format!("{label} {}", String::from_utf8_lossy(&project.directory.0))
                        .to_lowercase()
                        .contains(&filter)
                    {
                        rows.push(Row {
                            text: label,
                            choice: Choice(index, project.id),
                        });
                    }
                }
            }
        }
        rows.sort_by_cached_key(|row| row.text.to_lowercase());
        rows
    }

    pub(super) fn draw(&mut self, frame: &mut ratatui::Frame<'_>, workers: &[(String, Worker)]) {
        let rows = self.rows(workers);
        let selected = rows
            .iter()
            .position(|row| Some(row.choice) == self.selected)
            .or_else(|| (!rows.is_empty()).then_some(0));
        self.selected = selected.map(|index| rows[index].choice);
        self.list.select(selected);
        let items: Vec<_> = if rows.is_empty() {
            vec![ListItem::new("No matching projects")]
        } else {
            rows.into_iter()
                .map(|row| ListItem::new(row.text))
                .collect()
        };
        let list = List::new(items)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title(format!("Projects — {}", self.filter))
                    .title_bottom(" ↑/↓ Select · Enter Open · Esc Back "),
            )
            .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
        frame.render_stateful_widget(list, frame.area(), &mut self.list);
    }

    pub(super) fn key(
        &mut self,
        key: KeyEvent,
        workers: &[(String, Worker)],
    ) -> Option<(usize, ProjectId)> {
        match key.code {
            KeyCode::Enter => {
                return self
                    .selected
                    .map(|Choice(server, project)| (server, project));
            }
            KeyCode::Down | KeyCode::Up => {
                let choices: Vec<_> = self
                    .rows(workers)
                    .into_iter()
                    .map(|row| row.choice)
                    .collect();
                let index = choices
                    .iter()
                    .position(|choice| Some(*choice) == self.selected);
                let next = match index {
                    Some(index) if key.code == KeyCode::Up => index.saturating_sub(1),
                    Some(index) => (index + 1).min(choices.len().saturating_sub(1)),
                    None => 0,
                };
                self.selected = choices.get(next).copied();
            }
            KeyCode::Backspace => {
                self.filter.pop();
                self.selected = None;
            }
            KeyCode::Char(character) if !character.is_control() => {
                self.filter.push(character);
                self.selected = None;
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remote_only_does_not_insert_local() {
        let targets = parse("[[servers]]\nname = 'Remote'\nhost = 'muxy-server'")
            .unwrap()
            .unwrap();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].1.as_ref().unwrap().destination(), "muxy-server");
    }

    #[test]
    fn invalid_explicit_lists_do_not_fall_back_to_local() {
        assert!(parse("servers = []").is_err());
        assert!(parse("[[servers]]\nname = 'Ambiguous'\nlocal = true\nhost = 'remote'").is_err());
        assert!(parse("[[servers]]\nname = 'First'\nlocal = true\n[[servers]]\nname = 'Second'\nlocal = true").is_err());
    }
}
