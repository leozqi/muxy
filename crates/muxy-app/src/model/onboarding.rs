use std::sync::Arc;

use gpui::{AppContext as _, Context, Entity};
use muxy_app_core::qr::QrCode;
use muxy_app_core::{ProjectId, ServerId};
use muxy_protocol::{DeviceId, ListenerStatus, RemoteAccessSettings};
use muxy_ui::tr;

use super::AppModel;
use crate::boot::Work;
use crate::views::onboarding::art::ArtView;
use crate::views::overlays::Overlay;

pub(crate) const APP_STORE_URL: &str = "https://apps.apple.com/app/muxy/id6762464046";
pub(crate) const PLAY_STORE_URL: &str =
    "https://play.google.com/store/apps/details?id=com.muxy.app";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Step {
    Welcome,
    Server,
    Projects,
    Agents,
    Composer,
    Remote,
    Mobile,
    Shortcuts,
}

impl Step {
    pub(crate) const ALL: [Self; 8] = [
        Self::Welcome,
        Self::Server,
        Self::Projects,
        Self::Agents,
        Self::Composer,
        Self::Remote,
        Self::Mobile,
        Self::Shortcuts,
    ];

    pub(crate) fn index(self) -> usize {
        self as usize
    }

    pub(crate) fn next(self) -> Option<Self> {
        Self::ALL.get(self.index() + 1).copied()
    }

    pub(crate) fn previous(self) -> Option<Self> {
        Self::ALL.get(self.index().checked_sub(1)?).copied()
    }
}

#[derive(Default)]
pub(crate) struct PairAttempt {
    pub(crate) wanted: bool,
    turned_on: bool,
    known: Option<Vec<DeviceId>>,
    pub(crate) paired: Option<String>,
}

pub(crate) struct Tour {
    pub(crate) step: Step,
    pub(crate) art: Entity<ArtView>,
    pub(crate) pair: PairAttempt,
    known_projects: Option<Vec<ProjectId>>,
    known_servers: Option<Vec<ServerId>>,
    pub(crate) store_codes: [Option<Arc<QrCode>>; 2],
    pub(crate) added_project: Option<String>,
    pub(crate) added_server: Option<String>,
}

#[derive(Default)]
pub(crate) struct Onboarding {
    pub(crate) tour: Option<Tour>,
}

impl AppModel {
    pub(crate) fn open_onboarding(&mut self, cx: &mut Context<Self>) {
        if self.onboarding.tour.is_none() {
            let model = cx.weak_entity();
            let art = cx.new(|cx| ArtView::new(model, cx));
            self.onboarding.tour = Some(Tour {
                step: Step::Welcome,
                art,
                pair: PairAttempt::default(),
                known_projects: None,
                known_servers: None,
                store_codes: [APP_STORE_URL, PLAY_STORE_URL]
                    .map(|url| QrCode::encode(url).map(Arc::new)),
                added_project: None,
                added_server: None,
            });
        }
        self.open_overlay(Overlay::Onboarding, cx);
        self.focus_owner.request(&self.overlay_focus);
        cx.notify();
    }

    fn project_ids(&self) -> Vec<ProjectId> {
        self.state
            .projects()
            .iter()
            .map(|project| project.id)
            .collect()
    }

    fn server_ids(&self) -> Vec<ServerId> {
        self.settings.servers.iter().map(|entry| entry.id).collect()
    }

    pub(crate) fn step_onboarding(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(tour) = &self.onboarding.tour else {
            return;
        };
        let target = if forward {
            tour.step.next()
        } else {
            tour.step.previous()
        };
        match target {
            Some(step) => self.show_onboarding_step(step, cx),
            None if forward => self.finish_onboarding(cx),
            None => {}
        }
    }

    pub(crate) fn show_onboarding_step(&mut self, step: Step, cx: &mut Context<Self>) {
        let Some(tour) = &mut self.onboarding.tour else {
            return;
        };
        if tour.step == step {
            return;
        }
        let left_pairing = (tour.step == Step::Mobile).then(|| std::mem::take(&mut tour.pair));
        tour.step = step;
        let art = tour.art.clone();
        if let Some(attempt) = left_pairing {
            self.leave_onboarding_pairing(attempt.turned_on, cx);
        }
        match step {
            Step::Mobile => self.read_remote_access(cx),
            _ => {}
        }
        art.update(cx, |art, cx| art.show(step, cx));
        self.focus_owner.request(&self.overlay_focus);
        cx.notify();
    }

    pub(crate) fn finish_onboarding(&mut self, cx: &mut Context<Self>) {
        let tour = self.onboarding.tour.take();
        if matches!(self.overlay, Some(Overlay::Onboarding)) {
            self.close_overlay(cx);
        }
        if let Some(tour) = tour {
            self.leave_onboarding_pairing(tour.pair.turned_on, cx);
        }
        if !self.appearance.onboarding_completed {
            self.appearance.onboarding_completed = true;
            self.save_appearance(cx);
        }
        cx.notify();
    }

    pub(crate) fn add_project_from_onboarding(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        let known = self.project_ids();
        if let Some(tour) = &mut self.onboarding.tour {
            tour.known_projects = Some(known);
        }
        self.open_project_picker_on(ServerId::local(), window, cx);
    }

    pub(crate) fn add_server_from_onboarding(&mut self, cx: &mut Context<Self>) {
        let known = self.server_ids();
        if let Some(tour) = &mut self.onboarding.tour {
            tour.known_servers = Some(known);
        }
        self.open_server_form(None, cx);
    }

    pub(crate) fn sync_onboarding(&mut self, cx: &mut Context<Self>) {
        self.note_onboarding_additions();
        if self.overlay.is_some() || self.onboarding.tour.is_none() {
            return;
        }
        self.overlay = Some(Overlay::Onboarding);
        self.focus_owner.request(&self.overlay_focus);
        if self.onboarding_pairing_shown() {
            self.read_remote_access(cx);
        }
        cx.notify();
    }

    fn note_onboarding_additions(&mut self) {
        let Some(tour) = &mut self.onboarding.tour else {
            return;
        };
        if let Some(known) = &tour.known_projects
            && let Some(project) = self
                .state
                .projects()
                .iter()
                .rfind(|project| !known.contains(&project.id))
        {
            tour.added_project = Some(project.name.clone());
            tour.known_projects = None;
        }
        if let Some(known) = &tour.known_servers
            && let Some(entry) = self
                .settings
                .servers
                .iter()
                .rfind(|entry| !known.contains(&entry.id))
        {
            tour.added_server = Some(entry.name.clone());
            tour.known_servers = None;
        }
    }

    pub(super) fn onboarding_pairing_shown(&self) -> bool {
        matches!(self.overlay, Some(Overlay::Onboarding))
            && self
                .onboarding
                .tour
                .as_ref()
                .is_some_and(|tour| tour.step == Step::Mobile)
    }

    pub(crate) fn onboarding_hidden(&mut self, cx: &mut Context<Self>) {
        if !self.onboarding_pairing_shown() {
            self.withdraw_pairing(cx);
        }
    }

    pub(crate) fn hold_onboarding_focus(&self, window: &mut gpui::Window, cx: &gpui::App) {
        if matches!(self.overlay, Some(Overlay::Onboarding))
            && !self.dialogs.is_open()
            && !self.overlay_focus.contains_focused(window, cx)
        {
            self.overlay_focus.focus(window);
        }
    }

    pub(crate) fn pair_phone_in_onboarding(&mut self, cx: &mut Context<Self>) {
        if !self.onboarding_pairing_shown() {
            return;
        }
        if let Some(tour) = &mut self.onboarding.tour {
            tour.pair.wanted = true;
            tour.pair.paired = None;
            tour.pair.known = None;
        }
        self.client_access.error = None;
        if self.client_access.state.is_none() {
            self.read_remote_access(cx);
        }
        self.continue_onboarding_pairing(cx);
        cx.notify();
    }

    pub(crate) fn cancel_onboarding_pairing(&mut self, cx: &mut Context<Self>) {
        if let Some(tour) = &mut self.onboarding.tour {
            tour.pair.wanted = false;
        }
        self.cancel_pairing(cx);
        self.focus_owner.request(&self.overlay_focus);
    }

    pub(super) fn restore_client_access_before_quit(&mut self, cx: &mut Context<Self>) {
        let turned_on = self
            .onboarding
            .tour
            .as_ref()
            .is_some_and(|tour| tour.pair.turned_on);
        if !(turned_on || self.client_access.restore_off) || !self.client_access_available() {
            return;
        }
        let Some(settings) = self
            .client_access
            .state
            .as_ref()
            .map(|state| state.settings)
        else {
            return;
        };
        self.send(
            ServerId::local(),
            Work::WriteRemoteAccess(RemoteAccessSettings {
                enabled: false,
                ..settings
            }),
            cx,
        );
    }

    pub(super) fn continue_onboarding_pairing(&mut self, cx: &mut Context<Self>) {
        if !self.onboarding_pairing_shown() {
            return;
        }
        let Some(tour) = &mut self.onboarding.tour else {
            return;
        };
        let Some(state) = &self.client_access.state else {
            return;
        };
        if tour.pair.wanted && tour.pair.known.is_none() {
            tour.pair.known = Some(state.devices.iter().map(|device| device.id).collect());
        }
        if let Some(known) = &tour.pair.known
            && let Some(device) = state
                .devices
                .iter()
                .find(|device| !known.contains(&device.id))
        {
            tour.pair.paired = Some(device.name.clone());
            tour.pair.known = None;
            tour.pair.wanted = false;
            tour.pair.turned_on = false;
        }
        if tour.pair.wanted && self.client_access.error.is_some() {
            tour.pair.wanted = false;
            return;
        }
        if !tour.pair.wanted || self.client_access.busy {
            return;
        }
        if self.client_access.pairing.is_some() {
            tour.pair.wanted = false;
            return;
        }
        if !state.settings.enabled {
            tour.pair.turned_on = true;
            self.set_client_access(true, cx);
            if !self.client_access.busy
                && let Some(tour) = &mut self.onboarding.tour
            {
                tour.pair.wanted = false;
            }
            return;
        }
        match &state.status {
            ListenerStatus::Listening => {
                tour.pair.wanted = false;
                self.show_pairing_code(cx);
            }
            ListenerStatus::Failed(message) => {
                tour.pair.wanted = false;
                self.client_access.error = Some(tr!("Not listening: %@", message).to_string());
            }
            _ => {}
        }
    }

    fn leave_onboarding_pairing(&mut self, turned_on: bool, cx: &mut Context<Self>) {
        self.withdraw_pairing(cx);
        if turned_on {
            self.client_access.restore_off = true;
            self.settle_restored_access(cx);
        }
    }
}
