use std::{
    cell::{Cell, RefCell},
    collections::VecDeque,
    sync::Arc,
};

use servo::accesskit::{Action, ActionRequest, NodeId, TreeId, TreeUpdate};
use servo::{LoadStatus, PermissionRequest, WebResourceLoad, WebView, WebViewDelegate};
use url::Url;

use super::requests::{Opening, SharedFilter};
use super::types::{A11yFocusPolicy, ServoCursor, ServoEvent, ServoProducerError};

pub(super) struct Delegate {
    pub events: RefCell<VecDeque<ServoEvent>>,
    pub cursors: RefCell<VecDeque<ServoCursor>>,
    pub accessibility_updates: RefCell<VecDeque<(TreeUpdate, NodeId)>>,
    pub accessibility_active: Cell<bool>,
    accessibility_document: Cell<Option<TreeId>>,
    pub accessibility_focus_provenance: Cell<u32>,
    pub ready: Cell<bool>,
    pub visible: Cell<bool>,
    pub animating: Cell<bool>,
    pub requested_url: RefCell<String>,
    pub own_filter: SharedFilter,
    filter: SharedFilter,
    opening: Opening,
    pub wake: Arc<dyn Fn() + Send + Sync>,
}

impl Delegate {
    pub(super) fn new(
        url: String,
        filter: SharedFilter,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            events: RefCell::new(VecDeque::new()),
            cursors: RefCell::new(VecDeque::new()),
            accessibility_updates: RefCell::new(VecDeque::new()),
            accessibility_active: Cell::new(false),
            accessibility_document: Cell::new(None),
            accessibility_focus_provenance: Cell::new(0),
            ready: Cell::new(false),
            visible: Cell::new(true),
            animating: Cell::new(false),
            requested_url: RefCell::new(url),
            own_filter: SharedFilter::default(),
            filter,
            opening: Opening::default(),
            wake,
        }
    }

    pub(super) fn push(&self, event: ServoEvent) {
        self.events.borrow_mut().push_back(event);
        (self.wake)();
    }

    pub(super) fn frame_ready(&self) {
        self.ready.set(true);
        if self.visible.get() {
            (self.wake)();
        }
    }

    pub(super) fn push_accessibility_update(&self, wrapper: Option<TreeId>, update: TreeUpdate) {
        if !self.accessibility_active.get() {
            return;
        }
        let document_focus = if Some(update.tree_id) != wrapper {
            update.tree.as_ref().map_or(update.focus, |tree| tree.root)
        } else if update.nodes.is_empty() {
            update.focus
        } else {
            let graft = update
                .nodes
                .iter()
                .find_map(|(id, node)| Some((*id, node.tree_id()?)));
            let previous = self
                .accessibility_document
                .replace(graft.map(|(_, tree)| tree));
            match graft {
                Some((id, tree)) if Some(tree) == previous => id,
                _ => update.focus,
            }
        };
        self.accessibility_updates
            .borrow_mut()
            .push_back((update, document_focus));
        (self.wake)();
    }

    pub(super) fn accessibility_click(
        &self,
        target_tree: TreeId,
        target_node: NodeId,
    ) -> Result<ActionRequest, ServoProducerError> {
        if !self.visible.get() || self.accessibility_document.get() != Some(target_tree) {
            return Err(ServoProducerError::Input(
                "accessibility target is not this view's visible document".into(),
            ));
        }
        Ok(ActionRequest {
            action: Action::Click,
            target_tree,
            target_node,
            data: None,
        })
    }

    pub(super) fn deactivate_accessibility(&self) {
        self.accessibility_active.set(false);
        self.accessibility_document.set(None);
        self.accessibility_updates.borrow_mut().clear();
        self.accessibility_focus_provenance.set(0);
    }

    pub(super) fn poll_projected_accessibility_update(
        &self,
        policy: A11yFocusPolicy,
    ) -> Option<TreeUpdate> {
        let (mut update, document_focus) = self.accessibility_updates.borrow_mut().pop_front()?;
        let supplier_focus = update.focus;
        if policy == A11yFocusPolicy::DocumentRoot {
            update.focus = document_focus;
        }
        let count = self.accessibility_focus_provenance.get();
        if count < 32 {
            tracing::debug!(target: "grafting_servo::a11y",
                tree_id = %update.tree_id.0,
                supplier_focus = supplier_focus.0,
                projected_focus = update.focus.0,
                policy = policy.name(),
                "Servo accessibility focus projection");
            self.accessibility_focus_provenance.set(count + 1);
        }
        Some(update)
    }
}

impl WebViewDelegate for Delegate {
    fn notify_cursor_changed(&self, _: WebView, cursor: servo::Cursor) {
        use servo::Cursor as C;
        let cursor = match cursor {
            C::Pointer => ServoCursor::Pointer,
            C::Text | C::VerticalText => ServoCursor::Text,
            C::Grab => ServoCursor::Grab,
            C::Grabbing => ServoCursor::Grabbing,
            C::Crosshair => ServoCursor::Crosshair,
            C::Move | C::AllScroll => ServoCursor::Move,
            C::NResize | C::SResize | C::NsResize => ServoCursor::ResizeNs,
            C::EResize | C::WResize | C::EwResize => ServoCursor::ResizeEw,
            C::NeResize | C::SwResize | C::NeswResize => ServoCursor::ResizeNesw,
            C::NwResize | C::SeResize | C::NwseResize => ServoCursor::ResizeNwse,
            C::NotAllowed | C::NoDrop => ServoCursor::NotAllowed,
            C::None => ServoCursor::Hidden,
            _ => ServoCursor::Default,
        };
        self.cursors.borrow_mut().push_back(cursor);
        (self.wake)();
    }
    fn notify_accessibility_tree_update(&self, view: WebView, update: TreeUpdate) {
        self.push_accessibility_update(view.accesskit_tree_id(), update);
    }
    fn request_permission(&self, _: WebView, request: PermissionRequest) {
        request.deny();
    }
    fn load_web_resource(&self, view: WebView, load: WebResourceLoad) {
        let own = Some(&self.own_filter).filter(|own| own.is_set());
        let filter = own.unwrap_or(&self.filter);
        filter.judge(load, Some((&view, &self.opening)));
    }
    fn notify_new_frame_ready(&self, _: WebView) {
        self.frame_ready();
    }
    fn notify_animating_changed(&self, _: WebView, animating: bool) {
        self.animating.set(animating);
        if self.visible.get() {
            (self.wake)();
        }
    }
    fn notify_url_changed(&self, _: WebView, url: Url) {
        if self.opening.is_sent_on() {
            return;
        }
        self.opening.ended();
        *self.requested_url.borrow_mut() = url.to_string();
        self.push(ServoEvent::AddressChanged {
            url: url.to_string(),
        });
    }
    fn notify_page_title_changed(&self, _: WebView, title: Option<String>) {
        if self.opening.is_sent_on() {
            return;
        }
        self.push(ServoEvent::TitleChanged {
            title: title.unwrap_or_default(),
        });
    }
    fn notify_load_status_changed(&self, view: WebView, status: LoadStatus) {
        if self.opening.is_sent_on() {
            return;
        }
        let url = self.requested_url.borrow().clone();
        if matches!(status, LoadStatus::Complete | LoadStatus::Stopped) {
            self.opening.ended();
        }
        self.push(match status {
            LoadStatus::Started => ServoEvent::NavigationStarted { url },
            LoadStatus::HeadParsed => ServoEvent::NavigationCommitted { url },
            LoadStatus::Complete => ServoEvent::NavigationFinished {
                url,
                title: view.page_title(),
            },
            LoadStatus::Stopped => ServoEvent::NavigationStopped { url },
        });
    }
    fn notify_crashed(&self, _: WebView, reason: String, _: Option<String>) {
        self.deactivate_accessibility();
        self.push(ServoEvent::NavigationFailed {
            url: self.requested_url.borrow().clone(),
            reason,
        });
    }
}
