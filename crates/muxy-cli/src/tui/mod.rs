mod keys;
mod menu;
mod mouse;
mod servers;

use std::io;
use std::path::Path;
use std::sync::atomic::Ordering;

use muxy_app_core::PaneId;
use muxy_client::{SshTarget, Start};
use muxy_protocol::CursorShape;
use ratatui::crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEventKind},
    execute,
};
use ratatui::layout::Rect;

use crate::input::Input;
use crate::scroll::HistoryRequest;
use crate::state::{Result, State};
use crate::target::Target;
use crate::ui::{self, Mode, Overlay, Ui, layout::Chrome};
use crate::{
    terminal::{self, Host},
    worker::{Action, Shared, View, Worker, lock},
};

pub(crate) fn run(remote: Option<SshTarget>, folder: Option<&Path>) -> Result {
    terminal::require_interactive().map_err(|error| error.to_string())?;
    let configured = if remote.is_none() && folder.is_none() {
        servers::load()?
    } else {
        None
    };
    let executable = muxy_core::executable::current_path().map_err(|error| error.to_string())?;
    let _lease = muxy_client::local::bundle::acquire_runtime(&executable)
        .map_err(|error| error.to_string())?;
    if let Some(configured) = configured {
        let mut host = Host::enter().map_err(|error| error.to_string())?;
        let size = host.terminal.size().map_err(|error| error.to_string())?;
        let ui = Ui::default();
        let body = Chrome::new(Rect::new(0, 0, size.width, size.height), ui.sidebar()).body;
        let workers = configured
            .into_iter()
            .map(|(name, remote)| {
                let target = Target::new(remote).map_err(|error| format!("{name}: {error}"))?;
                Ok((name, Worker::start(target, None, body, None)?))
            })
            .collect::<Result<Vec<_>>>()?;
        let result = events(&mut host, &workers, ui, true);
        drop(host);
        drop(workers);
        return result;
    }
    let target = Target::new(remote).map_err(|error| error.to_string())?;
    let first = match (&target, folder) {
        (Target::Local { .. }, None) => None,
        _ => Some(
            target
                .connect(Start::IfNeeded)
                .map_err(|error| target.explain(error).to_string())?,
        ),
    };
    let open = match (folder, &first) {
        (Some(folder), Some(client)) => {
            Some(crate::manage::folder_project(client, folder).map_err(|error| error.to_string())?)
        }
        _ => None,
    };
    let mut host = Host::enter().map_err(|error| error.to_string())?;
    let size = host.terminal.size().map_err(|error| error.to_string())?;
    let ui = Ui::default();
    let body = Chrome::new(Rect::new(0, 0, size.width, size.height), ui.sidebar()).body;
    let worker = Worker::start(target, first, body, open)?;
    let workers = [(String::new(), worker)];
    let result = events(&mut host, &workers, ui, false);
    drop(host);
    drop(workers);
    result
}

fn events(host: &mut Host, workers: &[(String, Worker)], mut ui: Ui, configured: bool) -> Result {
    let mut active = 0;
    let mut picker: Option<servers::Picker> = None;
    let mut focused = true;
    for (_, worker) in &workers[1..] {
        lock(&worker.shared).host_unfocused = true;
    }
    let events = terminal::Events::start().map_err(|error| error.to_string())?;
    let mut pointer = mouse::Pointer::default();
    let mut capturing = true;
    let mut shape = None;
    loop {
        if host.stop.load(Ordering::Acquire) || terminal::require_interactive().is_err() {
            return Ok(());
        }
        if host
            .resume_if_needed(&events)
            .map_err(|error| error.to_string())?
        {
            capturing = true;
        }
        if capturing != ui.mouse {
            capturing = ui.mouse;
            let result = if capturing {
                execute!(io::stdout(), event::EnableMouseCapture)
            } else {
                execute!(io::stdout(), event::DisableMouseCapture)
            };
            result.map_err(|error| error.to_string())?;
            pointer = mouse::Pointer::default();
            ui.hover = None;
        }
        let worker = &workers[active].1;
        if let Some(result) = prepare_frame(host, worker, &mut ui, configured)? {
            return result;
        }
        update_cursor(worker, &mut shape)?;
        pointer.tick(worker, &mut ui);
        host.terminal
            .draw(|frame| {
                if let Some(picker) = &mut picker {
                    picker.draw(frame, workers);
                } else {
                    ui::draw(frame, &lock(&worker.shared), &mut ui, workers, active);
                }
            })
            .map_err(|error| error.to_string())?;
        let Some(event) = events.next().map_err(|error| error.to_string())? else {
            continue;
        };
        if matches!(event, Event::FocusGained | Event::FocusLost) {
            focused = matches!(event, Event::FocusGained);
            if let Err(error) = host_focus(worker, focused) {
                lock(&worker.shared).say(error);
            }
            continue;
        }
        if picker.is_some() {
            if let Some(next) = pick_project(&event, &mut picker, workers)
                && next != active
            {
                switch_server(worker, &workers[next].1, focused, &mut ui, &mut pointer);
                active = next;
            }
            continue;
        }
        let result = match event {
            Event::Key(key) if key.kind != KeyEventKind::Release => {
                if configured && ui.mode == Mode::Prefix && key.code == KeyCode::Char('s') {
                    ui.mode = Mode::Normal;
                    picker = Some(servers::Picker::default());
                    Ok(())
                } else if configured && ui.mode == Mode::Prefix && key.code == KeyCode::Char('d') {
                    return Ok(());
                } else {
                    keys::key(key, worker, &mut ui)
                }
            }
            Event::Paste(text) => paste(worker, &mut ui, text),
            Event::Mouse(event) => pointer.handle(event, worker, &mut ui),
            Event::Resize(_, _) => host.terminal.clear().map_err(|error| error.to_string()),
            Event::Key(_) | Event::FocusGained | Event::FocusLost => Ok(()),
        };
        if let Err(error) = result {
            lock(&worker.shared).say(error);
        }
        if let Some(target) = ui.server_click.take() {
            let (next, result) = match target {
                ui::Target::ServerProject(next, project) => {
                    (next, workers[next].1.send(Action::Open(project)))
                }
                ui::Target::ServerAgent(next, session, project) => {
                    (next, mouse::open_agent(&workers[next].1, session, project))
                }
                _ => continue,
            };
            if let Err(error) = result {
                lock(&worker.shared).say(error);
            } else if next != active {
                switch_server(worker, &workers[next].1, focused, &mut ui, &mut pointer);
                active = next;
            }
        }
    }
}

fn switch_server(
    from: &Worker,
    to: &Worker,
    focused: bool,
    ui: &mut Ui,
    pointer: &mut mouse::Pointer,
) {
    let _ = host_focus(from, false);
    let _ = host_focus(to, focused);
    let mut next = Ui::default();
    next.mouse = ui.mouse;
    next.sidebar_shown = ui.sidebar_shown;
    next.sidebar_width = ui.sidebar_width;
    next.sidebar_scroll = ui.sidebar_scroll;
    next.agent_scroll = ui.agent_scroll;
    *ui = next;
    *pointer = mouse::Pointer::default();
}

fn prepare_frame(
    host: &Host,
    worker: &Worker,
    ui: &mut Ui,
    configured: bool,
) -> Result<Option<Result>> {
    let size = host.terminal.size().map_err(|error| error.to_string())?;
    *lock(&worker.viewport) =
        Chrome::new(Rect::new(0, 0, size.width, size.height), ui.sidebar()).body;
    {
        let mut shared = lock(&worker.shared);
        if let Some(id) = shared.confirm.take() {
            ui.overlay = Overlay::Confirm(id);
            ui.mode = Mode::Normal;
        }
        if let Some(result) = &shared.exit
            && (!configured || result.is_ok())
        {
            return Ok(Some(result.clone()));
        }
        forget_closed(&shared, ui);
    }
    copy_clipboard(worker);
    if let Err(error) = report_focus(worker) {
        lock(&worker.shared).say(error);
    }
    Ok(None)
}

fn update_cursor(worker: &Worker, shape: &mut Option<CursorShape>) -> Result {
    let next = {
        let shared = lock(&worker.shared);
        focused_pane(&shared)
            .and_then(|pane| shared.views.get(&pane))
            .map(|view| view.terminal.grid.cursor.shape)
    };
    if *shape != next {
        *shape = next;
        let style = match next {
            Some(CursorShape::Bar) => cursor::SetCursorStyle::SteadyBar,
            Some(CursorShape::Underline) => cursor::SetCursorStyle::SteadyUnderScore,
            _ => cursor::SetCursorStyle::SteadyBlock,
        };
        execute!(io::stdout(), style).map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn pick_project(
    event: &Event,
    picker: &mut Option<servers::Picker>,
    workers: &[(String, Worker)],
) -> Option<usize> {
    let Event::Key(key) = event else { return None };
    if key.kind == KeyEventKind::Release {
        return None;
    }
    if key.code == KeyCode::Esc {
        *picker = None;
        return None;
    }
    let (server, project) = picker.as_mut()?.key(*key, workers)?;
    let worker = &workers[server].1;
    if let Err(error) = worker.send(Action::Open(project)) {
        lock(&worker.shared).say(error);
        return None;
    }
    *picker = None;
    Some(server)
}

fn paste(worker: &Worker, ui: &mut Ui, text: String) -> Result {
    if ui.mode == Mode::Prefix {
        ui.mode = Mode::Normal;
    }
    if let Overlay::Rename { text: name, .. } = &mut ui.overlay {
        name.extend(text.chars().filter(|character| !character.is_control()));
    } else if ui.overlay == Overlay::None && ui.mode == Mode::Normal {
        return to_terminal(worker, ui, Input::Paste(text));
    }
    Ok(())
}

fn forget_closed(shared: &Shared, ui: &mut Ui) {
    let open = |pane: PaneId| {
        shared
            .state
            .as_ref()
            .and_then(State::tab)
            .is_some_and(|tab| tab.panes.contains_key(&pane))
    };
    if ui.selection.is_some_and(|selection| !open(selection.pane)) {
        ui.selection = None;
    }
    let in_project = |pane: PaneId| {
        shared
            .state
            .as_ref()
            .and_then(State::active_project)
            .is_some_and(|project| project.tabs.iter().any(|tab| tab.panes.contains_key(&pane)))
    };
    let gone = match &ui.overlay {
        Overlay::Confirm(closing) => !open(closing.pane()),
        Overlay::Rename { pane, .. } => !in_project(*pane),
        _ => false,
    };
    if gone {
        ui.overlay = Overlay::None;
    }
    if matches!(ui.mode, Mode::Scroll | Mode::Resize) && focused_pane(shared).is_none() {
        ui.mode = Mode::Normal;
    }
}

pub(super) fn focused_pane(shared: &Shared) -> Option<PaneId> {
    shared
        .state
        .as_ref()
        .and_then(State::tab)
        .map(|tab| tab.focus)
}

fn to_terminal(worker: &Worker, ui: &mut Ui, input: Input) -> Result {
    ui.selection = None;
    {
        let mut shared = lock(&worker.shared);
        if let Some(pane) = focused_pane(&shared)
            && let Some(view) = shared.views.get_mut(&pane)
        {
            view.scroll.bottom();
        }
    }
    worker.typing(input)
}

fn scroll(worker: &Worker, pane: PaneId, rows: Option<isize>) {
    let mut shared = lock(&worker.shared);
    let Some(view) = shared
        .views
        .get_mut(&pane)
        .filter(|view| !view.ended && view.channel().is_some())
    else {
        return;
    };
    let height = usize::from(view.viewport.rows);
    let request: Option<HistoryRequest> = match rows {
        Some(rows) => view.scroll.by(rows, &view.terminal.grid, height),
        None => view.scroll.to(usize::MAX, &view.terminal.grid, height),
    };
    if let (Some(request), Some(channel)) = (request, view.channel()) {
        worker.history.fetch(&mut shared, channel, request);
    }
}

fn host_focus(worker: &Worker, gained: bool) -> Result {
    lock(&worker.shared).host_unfocused = !gained;
    report_focus(worker)
}

fn report_focus(worker: &Worker) -> Result {
    let mut shared = lock(&worker.shared);
    let next = focused_pane(&shared)
        .and_then(|pane| shared.views.get(&pane))
        .filter(|view| view.input.focus_events && !view.ended && !shared.host_unfocused)
        .and_then(View::channel);
    if shared.focus == next {
        return Ok(());
    }
    let Some(client) = shared.client.clone() else {
        shared.focus = None;
        return Ok(());
    };
    let old = shared.focus.and_then(|channel| {
        shared
            .views
            .values()
            .any(|view| view.channel() == Some(channel) && view.input.focus_events && !view.ended)
            .then_some(channel)
    });
    shared.focus = next;
    drop(shared);
    if let Some(channel) = old {
        worker
            .input
            .send(client.clone(), channel, b"\x1b[O".to_vec())?;
    }
    if let Some(channel) = next {
        worker.input.send(client, channel, b"\x1b[I".to_vec())?;
    }
    Ok(())
}

fn copy_clipboard(worker: &Worker) {
    let Some(text) = lock(&worker.shared).clipboard.take() else {
        return;
    };
    let count = text.chars().count();
    let message = match crate::clipboard::copy(&text) {
        Ok(copied) => copied.message(count),
        Err(error) => error.to_string(),
    };
    lock(&worker.shared).say(message);
}
