use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Context, Window};
use muxy_app_core::Tab;
use muxy_ui::webview::Cover;

use super::AppModel;

type Occlusion = (Option<gpui::EntityId>, Cover);
#[derive(Default)]
pub(crate) struct Webviews {
    pub occlusions: Rc<RefCell<Vec<Occlusion>>>,
}

impl AppModel {
    pub(crate) fn sync_webviews(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.webviews.occlusions.borrow_mut().clear();
        let coverage = self.coverage();
        let resizing = self.resizing_surfaces(window, cx);
        self.spinners
            .set_blocked(resizing || coverage.hides_spinners());
    }

    fn resizing_surfaces(&self, window: &Window, cx: &gpui::App) -> bool {
        self.sidebar_resize.is_some()
            || self.agents_panel.resize.is_active()
            || self.split_resize.active()
            || self.layout_drag_pending()
            || self.floating.drag.is_some()
            || self
                .composer
                .view
                .as_ref()
                .is_some_and(|view| view.read(cx).sizing(window).resize_state().is_active())
    }

    pub(crate) fn webview_title<'a>(&'a self, tab: &'a Tab, cx: &'a gpui::App) -> &'a str {
        if let Some(title) = &tab.custom_title {
            return title;
        }
        tab.displayed_pane(self.state.shown_pane(tab))
            .map_or("", |pane| self.pane_title(pane, cx))
    }

    pub(crate) fn pane_title<'a>(
        &'a self,
        pane: &'a muxy_app_core::Pane,
        _cx: &'a gpui::App,
    ) -> &'a str {
        &pane.title
    }
}

impl AppModel {
    pub(crate) fn webview_occlusion(&self) -> gpui::AnyElement {
        self.webview_occlusion_except(None)
    }

    pub(crate) fn webview_occlusion_except(
        &self,
        except: Option<gpui::EntityId>,
    ) -> gpui::AnyElement {
        use gpui::{IntoElement, Styled};
        let occlusions = self.webviews.occlusions.clone();
        gpui::canvas(
            move |bounds, _, _| occlusions.borrow_mut().push((except, bounds.into())),
            |_, (), _, _| (),
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .into_any_element()
    }

    pub(crate) fn apply_webview_regions(&self, _cx: &gpui::App) -> gpui::AnyElement {
        use gpui::{IntoElement, Styled};
        let covers = self.webviews.occlusions.clone();
        let spinners = self.spinners.clone();
        gpui::canvas(
            |_, _, _| (),
            move |_, (), _, _| {
                spinners.present(&covers.borrow());
            },
        )
        .absolute()
        .size_full()
        .into_any_element()
    }
}
