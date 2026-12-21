use muxy_protocol::ProjectId;
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::Paragraph,
};

use super::{Target, Ui, clean, sidebar, theme, truncate};
use crate::projects;
use crate::worker::{Shared, Worker, lock};

struct Row {
    line: Line<'static>,
    target: Option<Target>,
}

pub(crate) fn project_label(project: &str, server: &str) -> String {
    format!("{}@{}", clean(project), clean(server))
}

pub(super) fn draw(
    frame: &mut Frame<'_>,
    workers: &[(String, Worker)],
    active: usize,
    shared: &Shared,
    ui: &mut Ui,
    area: Rect,
) {
    if area.width < 2 || area.height == 0 {
        return;
    }
    let area = sidebar::draw_edge(frame, ui, area);
    let footer = u16::from(area.height >= 3);
    let width = usize::from(area.width).saturating_sub(1);
    let mut projects = Vec::new();
    let mut agents = Vec::new();
    for (index, (name, worker)) in workers.iter().enumerate() {
        if index == active {
            collect(shared, index, name, true, width, &mut projects, &mut agents);
        } else {
            collect(
                &lock(&worker.shared),
                index,
                name,
                false,
                width,
                &mut projects,
                &mut agents,
            );
        }
    }
    projects.sort_by_cached_key(|(label, _)| label.to_lowercase());
    let projects: Vec<_> = projects.into_iter().map(|(_, row)| row).collect();
    let height = area.height - footer;
    let agent_height = u16::try_from(agents.len() + 1)
        .unwrap_or(u16::MAX)
        .min(height / 2);
    let project_height = height - agent_height;
    draw_list(
        frame,
        ui,
        Rect::new(area.x, area.y, area.width, project_height),
        " projects",
        &projects,
        false,
    );
    draw_list(
        frame,
        ui,
        Rect::new(area.x, area.y + project_height, area.width, agent_height),
        " agents",
        &agents,
        true,
    );
    if footer > 0 {
        sidebar::footer_row(
            frame,
            shared,
            ui,
            Rect::new(area.x, area.bottom() - 1, area.width, 1),
        );
    }
}

fn collect(
    shared: &Shared,
    index: usize,
    name: &str,
    active: bool,
    width: usize,
    projects: &mut Vec<(String, Row)>,
    agents: &mut Vec<Row>,
) {
    let online = shared
        .client
        .as_ref()
        .is_some_and(muxy_client::Client::is_connected);
    agents.push(Row {
        line: Line::from(vec![
            Span::styled(" ● ", theme::connected(online)),
            Span::styled(
                truncate(&clean(name), width.saturating_sub(3)),
                theme::strong(),
            ),
        ]),
        target: None,
    });
    // Do not offer actions against stale catalogs after a disconnect.
    let Some(catalog) = shared.catalog.as_ref().filter(|_| online) else {
        return;
    };
    let state = shared.state.as_ref();
    for entry in projects::tree(catalog) {
        let project = entry.project;
        let current = active && state.and_then(|state| state.active) == Some(project.id);
        let label = project_label(&project.name, name);
        let dot = theme::activity(super::project_activity(shared, project.id));
        let mut spans = vec![
            Span::styled(if current { "▌" } else { " " }, theme::accent()),
            Span::styled(
                fit_project(
                    &project.name,
                    name,
                    width.saturating_sub(if dot.is_some() { 3 } else { 1 }),
                ),
                if current {
                    theme::strong()
                } else {
                    theme::text()
                },
            ),
        ];
        if let Some((dot, style)) = dot {
            spans.extend([Span::raw(" "), Span::styled(dot, style)]);
        }
        projects.push((
            label,
            Row {
                line: Line::from(spans),
                target: Some(Target::ServerProject(index, project.id)),
            },
        ));
    }
    let server_agents = sidebar::agents(shared);
    let count = server_agents.len();
    for (offset, (agent, indicator)) in server_agents.into_iter().enumerate() {
        let project = project_name(catalog, agent.project);
        let (dot, style) = theme::activity(indicator).unwrap_or(("·", theme::muted()));
        let label = format!("{} · {}", agent.provider.name(), project);
        agents.push(Row {
            line: Line::from(vec![
                Span::styled(
                    if offset + 1 == count {
                        "  └─ "
                    } else {
                        "  ├─ "
                    },
                    theme::muted(),
                ),
                Span::styled(dot, style),
                Span::raw(" "),
                Span::styled(truncate(&label, width.saturating_sub(7)), theme::text()),
            ]),
            target: Some(Target::ServerAgent(index, agent.session, agent.project)),
        });
    }
}

fn project_name(catalog: &muxy_protocol::CatalogPage, id: ProjectId) -> String {
    catalog
        .projects
        .iter()
        .find(|p| p.id == id)
        .map_or_else(|| "Unknown project".to_owned(), |p| clean(&p.name))
}

fn fit_project(project: &str, server: &str, width: usize) -> String {
    let suffix = format!("@{}", clean(server));
    let suffix_width = Span::raw(suffix.as_str()).width();
    if suffix_width >= width {
        truncate(&project_label(project, server), width)
    } else {
        format!(
            "{}{suffix}",
            truncate(&clean(project), width - suffix_width)
        )
    }
}

fn draw_list(
    frame: &mut Frame<'_>,
    ui: &mut Ui,
    area: Rect,
    title: &'static str,
    rows: &[Row],
    agents: bool,
) {
    if area.height == 0 {
        return;
    }
    frame.render_widget(
        Paragraph::new(title).style(theme::muted().patch(theme::strong())),
        Rect::new(area.x, area.y, area.width, 1),
    );
    let list = Rect::new(area.x, area.y + 1, area.width, area.height - 1);
    if list.height == 0 {
        return;
    }
    let scroll = if agents {
        &mut ui.agent_scroll
    } else {
        &mut ui.sidebar_scroll
    };
    *scroll = (*scroll).min(rows.len().saturating_sub(usize::from(list.height)));
    let offset = *scroll;
    ui.hits.push((
        list,
        if agents {
            Target::AgentList
        } else {
            Target::SidebarList
        },
    ));
    for (y, row) in (list.y..list.bottom()).zip(rows.iter().skip(offset)) {
        let rect = Rect::new(list.x, y, list.width, 1);
        let mut line = row.line.clone();
        if let Some(target) = row.target {
            if ui.hovers(rect) {
                for span in &mut line.spans {
                    if span.style == theme::text() {
                        span.style = theme::accent();
                    }
                }
            }
            ui.hits.push((rect, target));
        }
        frame.render_widget(Paragraph::new(line), rect);
    }
    sidebar::scrollbar(frame, list, offset, rows.len());
}
