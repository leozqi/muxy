use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Context, Window};
use muxy_app_core::{PaneContent, PaneId, Tab};
use muxy_ui::webview::Cover;

use super::AppModel;

type Occlusion = (Option<gpui::EntityId>, Cover);
type Grip = (
    Option<gpui::EntityId>,
    gpui::Bounds<gpui::Pixels>,
    gpui::CursorStyle,
);

#[derive(Default)]
pub(crate) struct Webviews {
    pub occlusions: Rc<RefCell<Vec<Occlusion>>>,
    grips: Rc<RefCell<Vec<Grip>>>,
}

impl AppModel {
    pub(crate) fn sync_webviews(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.webviews.occlusions.borrow_mut().clear();
        self.webviews.grips.borrow_mut().clear();
        let coverage = self.coverage();
        let resizing = self.resizing_surfaces(window, cx);
        self.spinners
            .set_blocked(resizing || coverage.hides_spinners());
        self.present_page_panes(coverage.hides_webviews(), resizing, window, cx);
    }

    pub(crate) fn present_page_panes(
        &mut self,
        blocked: bool,
        resizing: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.rehome_pages(window, cx);
        self.sync_browsers(blocked, resizing, window, cx);
    }

    pub(crate) fn page_window(&self, pane: PaneId) -> gpui::WindowId {
        self.tab_windows
            .page_home(pane)
            .unwrap_or_else(|| self.window.window_id())
    }

    fn rehome_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let here = window.window_handle().window_id();
        for pane in self.visible_panes() {
            if self.page_window(pane) == here {
                continue;
            }
            let moved = if let Some(view) = self.browser_view(pane).cloned() {
                let moved = view.read(cx).native.move_to_window(window);
                if moved.is_ok() {
                    self.resubscribe_browser(pane, &view, window, cx);
                }
                Some(moved)
            } else {
                None
            };
            match moved {
                Some(Ok(())) => {
                    self.tab_windows
                        .set_page_home(pane, here, self.window.window_id());
                    if self.active_pane() == Some(pane) {
                        self.focus_owner.request_active_pane();
                    }
                    window.refresh();
                }
                Some(Err(error)) => self.set_banner_error(Some(error)),
                None => {}
            }
        }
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

    pub(super) fn pane_drag_available(&self, pane: PaneId) -> bool {
        self.state
            .pane_tab(pane)
            .and_then(|tab| self.tab(tab))
            .is_some_and(|tab| tab.zoomed.is_none())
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
        cx: &'a gpui::App,
    ) -> &'a str {
        if matches!(pane.content, PaneContent::Browser(_))
            && let Some(title) = self.browser_title(pane.id, cx)
        {
            return title;
        }
        &pane.title
    }
}

pub(super) fn dispatch_shortcut(key: gpui::Keystroke, window: &Window, cx: &mut gpui::App) {
    window.defer(cx, move |window, cx| {
        window.dispatch_keystroke(key, cx);
    });
}

impl AppModel {
    pub(crate) fn blur_webviews(&self, cx: &gpui::App) {
        for surface in self.browsers.views.values() {
            surface.view.read(cx).native.blur();
        }
    }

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

    pub(crate) fn webview_layer(&self, owner: gpui::EntityId) -> gpui::AnyElement {
        use gpui::{IntoElement, Styled};
        let occlusions = self.webviews.occlusions.clone();
        gpui::canvas(
            move |_, _, _| {
                occlusions
                    .borrow_mut()
                    .push((Some(owner), Cover::default()));
            },
            |_, (), _, _| (),
        )
        .absolute()
        .size_0()
        .into_any_element()
    }

    pub(crate) fn webview_grips(
        &self,
        owner: Option<gpui::EntityId>,
    ) -> impl Fn(gpui::CursorStyle) -> gpui::AnyElement + 'static {
        use gpui::{IntoElement, Styled};
        let grips = self.webviews.grips.clone();
        move |cursor| {
            let grips = grips.clone();
            gpui::canvas(
                move |bounds, window, _| {
                    let visible = bounds.intersect(&window.content_mask().bounds);
                    grips.borrow_mut().push((owner, visible, cursor));
                },
                |_, (), _, _| (),
            )
            .absolute()
            .size_full()
            .into_any_element()
        }
    }

    pub(crate) fn webview_grip(
        &self,
        owner: Option<gpui::EntityId>,
        cursor: gpui::CursorStyle,
    ) -> gpui::AnyElement {
        use gpui::{IntoElement, Styled};
        let grips = self.webviews.grips.clone();
        gpui::canvas(
            move |bounds, window, _| {
                let visible = bounds.intersect(&window.content_mask().bounds);
                grips.borrow_mut().push((owner, visible, cursor));
            },
            |_, (), _, _| (),
        )
        .absolute()
        .size_full()
        .into_any_element()
    }

    pub(crate) fn apply_webview_regions(&self, cx: &gpui::App) -> gpui::AnyElement {
        use gpui::{IntoElement, Styled};
        let main = self.window.window_id();
        let browsers_elsewhere: Vec<_> = self
            .browsers
            .views
            .iter()
            .filter(|(pane, _)| self.page_window(**pane) != main)
            .map(|(_, surface)| surface.view.read(cx).native.clone())
            .collect();
        let browsers: Vec<_> = self
            .browsers
            .views
            .iter()
            .filter(|(pane, _)| self.page_window(**pane) == main)
            .map(|(_, surface)| {
                (
                    surface.view.entity_id(),
                    surface.view.read(cx).native.clone(),
                )
            })
            .collect();
        let occlusions = self.webviews.occlusions.clone();
        let covers = self.webviews.occlusions.clone();
        let grips = self.webviews.grips.clone();
        let spinners = self.spinners.clone();
        gpui::canvas(
            move |_, window, _| {
                for view in &browsers_elsewhere {
                    view.occlude(&[], window);
                    view.set_grips(&[]);
                }
                for (id, view) in &browsers {
                    view.occlude(&occlusions_for(*id, &occlusions.borrow()), window);
                    view.set_grips(&grips_for(*id, true, &grips.borrow()));
                }
            },
            move |_, (), _, _| {
                spinners.present(&covers.borrow());
            },
        )
        .absolute()
        .size_full()
        .into_any_element()
    }
}

impl AppModel {
    pub(crate) fn webview_glyph(
        &self,
        tab: &Tab,
        size: gpui::Pixels,
        foreground: gpui::Hsla,
        cx: &gpui::App,
    ) -> Option<gpui::AnyElement> {
        let pane = tab.displayed_pane(self.state.shown_pane(tab))?;
        if tab.pinned {
            return None;
        }
        self.page_glyph(pane, size, foreground, cx)
    }

    pub(crate) fn page_glyph(
        &self,
        pane: &muxy_app_core::Pane,
        size: gpui::Pixels,
        foreground: gpui::Hsla,
        cx: &gpui::App,
    ) -> Option<gpui::AnyElement> {
        matches!(pane.content, PaneContent::Browser(_))
            .then(|| self.browser_glyph(pane.id, size, foreground, cx))
    }
}

fn grips_for(
    id: gpui::EntityId,
    pane: bool,
    grips: &[Grip],
) -> Vec<(gpui::Bounds<gpui::Pixels>, gpui::CursorStyle)> {
    grips
        .iter()
        .filter(|(owner, _, _)| *owner == Some(id) || (pane && owner.is_none()))
        .map(|(_, bounds, cursor)| (*bounds, *cursor))
        .collect()
}

fn occlusions_for(id: gpui::EntityId, occlusions: &[Occlusion]) -> Vec<Cover> {
    let start = occlusions
        .iter()
        .position(|(owner, _)| *owner == Some(id))
        .map_or(0, |index| index + 1);
    occlusions[start..]
        .iter()
        .filter(|(_, cover)| !cover.bounds.is_empty())
        .map(|(_, cover)| cover.clone())
        .collect()
}
