use crate::actions;
use crate::config::{ButtonAction, Config, LayerMode, MonitorSelection, ThemeMode};
use crate::desktop::{self, DesktopEntry, ResolvedApp};
use crate::drawer::AppDrawer;
use crate::niri::{self, IpcMessage, NiriWindow, WindowTracker};
use crate::stats_ipc::{self, IpcRequest, IpcResponse};
use crate::style::{self, EffectiveLayout};
use crate::system_stats::StatsCollector;
use crate::tray::TrayManager;
use crate::tray_popup::TrayPopup;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, DrawingArea,
    EventControllerLegacy, EventControllerMotion, GestureClick, GestureDrag, GestureLongPress,
    Image, Label, Orientation, Overflow, PolicyType, Popover, PositionType, PropagationPhase,
    Revealer, RevealerTransitionType, ScrolledWindow, Settings,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

const STARTUP_REVEAL_MS: u64 = 2000;
const TOUCH_REVEAL_HOLD_MS: u64 = 2600;
const TOUCH_AFTER_INTERACTION_MS: u64 = 2200;
const SWIPE_UP_THRESHOLD: f64 = -18.0;
const SWIPE_DOWN_THRESHOLD: f64 = 24.0;

struct SharedContext {
    app: Application,
    base_config: Config,
    base_config_path: PathBuf,
    desktop_entries: HashMap<String, DesktopEntry>,
    tracker: WindowTracker,
    ipc_connected: bool,
    stats_collector: Rc<RefCell<StatsCollector>>,
    tray_manager: TrayManager,
    next_scope_id: usize,
    instances: HashMap<usize, Rc<DockInstance>>,
}

struct DockInstance {
    window: ApplicationWindow,
    app_drawer: AppDrawer,
    tray_popup: TrayPopup,
    state: Rc<RefCell<DockState>>,
    widgets: Rc<DockWidgets>,
    auto_hide: Rc<AutoHideController>,
}

impl DockInstance {
    fn close(&self) {
        self.app_drawer.close();
        self.tray_popup.close();
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_remove_provider_for_display(&display, &self.widgets.css_provider);
        }
        self.window.close();
    }
}

struct DockState {
    config: Config,
    scope_class: String,
    target_monitor: Option<gdk::Monitor>,
    desktop_entries: HashMap<String, DesktopEntry>,
    pinned_apps: Vec<ResolvedApp>,
    tracker: WindowTracker,
    ipc_connected: bool,
    unpinned_signature: Vec<String>,
    launching: LaunchBounceTracker,
    pinned_buttons: Vec<(ResolvedApp, glib::WeakRef<Button>)>,
}

const LAUNCH_BOUNCE_TIMEOUT_MS: i64 = 12_000;
const LAUNCH_BOUNCE_NO_IPC_MS: i64 = 3_000;

#[derive(Debug, Default)]
struct LaunchBounceTracker {
    deadlines_ms: HashMap<String, i64>,
}

impl LaunchBounceTracker {
    fn start(&mut self, key: String, now_ms: i64, ipc_connected: bool) -> u64 {
        let ttl = if ipc_connected {
            LAUNCH_BOUNCE_TIMEOUT_MS
        } else {
            LAUNCH_BOUNCE_NO_IPC_MS
        };
        self.deadlines_ms.insert(key, now_ms + ttl);
        ttl as u64
    }

    fn is_bouncing(&self, key: &str, now_ms: i64) -> bool {
        self.deadlines_ms
            .get(key)
            .map(|&deadline| now_ms < deadline)
            .unwrap_or(false)
    }

    fn prune(&mut self, pinned: &[ResolvedApp], tracker: &WindowTracker, now_ms: i64) {
        self.deadlines_ms.retain(|key, &mut deadline| {
            if now_ms >= deadline {
                return false;
            }
            let opened = pinned.iter().any(|app| {
                app_launch_key(app) == *key
                    && !tracker
                        .windows_matching(|id| app.matches_app_id(id))
                        .is_empty()
            });
            !opened
        });
    }
}

fn app_launch_key(app: &ResolvedApp) -> String {
    if let Some(ref id) = app.desktop_id {
        return id.to_ascii_lowercase();
    }
    if !app.key.trim().is_empty() {
        return app.key.to_ascii_lowercase();
    }
    app.name.to_ascii_lowercase()
}

fn drawer_app_matches_pinned(drawer_app: &ResolvedApp, pinned: &ResolvedApp) -> bool {
    if let (Some(a), Some(b)) = (&drawer_app.desktop_id, &pinned.desktop_id) {
        if a.eq_ignore_ascii_case(b) {
            return true;
        }
    }
    if drawer_app
        .match_app_ids
        .iter()
        .any(|aid| pinned.matches_app_id(aid))
    {
        return true;
    }
    if let Some(ref did) = drawer_app.desktop_id {
        if pinned.matches_app_id(did) {
            return true;
        }
    }
    matches!(
        (drawer_app.command.first(), pinned.command.first()),
        (Some(a), Some(b)) if !a.is_empty() && a == b
    )
}

fn start_launch_bounce(state: &Rc<RefCell<DockState>>, app: &ResolvedApp) {
    let key = app_launch_key(app);
    let now = now_ms();
    let delay_ms = {
        let mut st = state.borrow_mut();
        let ipc_connected = st.ipc_connected;
        let ttl = st.launching.start(key.clone(), now, ipc_connected);
        for (pinned, btn_weak) in &st.pinned_buttons {
            if app_launch_key(pinned) == key {
                if let Some(btn) = btn_weak.upgrade() {
                    btn.add_css_class("launching");
                }
            }
        }
        ttl
    };
    let state_weak = Rc::downgrade(state);
    glib::timeout_add_local_once(Duration::from_millis(delay_ms + 25), move || {
        if let Some(st) = state_weak.upgrade() {
            sync_launch_classes(&st);
        }
    });
}

fn start_launch_bounce_if_pinned(state: &Rc<RefCell<DockState>>, drawer_app: &ResolvedApp) {
    let target = {
        let st = state.borrow();
        st.pinned_apps
            .iter()
            .find(|pinned| {
                drawer_app_matches_pinned(drawer_app, pinned)
                    && st
                        .tracker
                        .windows_matching(|id| pinned.matches_app_id(id))
                        .is_empty()
            })
            .cloned()
    };
    if let Some(pinned) = target {
        start_launch_bounce(state, &pinned);
    }
}

fn sync_launch_classes(state: &Rc<RefCell<DockState>>) {
    let now = now_ms();
    let mut st = state.borrow_mut();
    let pinned_clone = st.pinned_apps.clone();
    let tracker_clone = st.tracker.clone();
    st.launching.prune(&pinned_clone, &tracker_clone, now);
    for (pinned, btn_weak) in &st.pinned_buttons {
        if let Some(btn) = btn_weak.upgrade() {
            let key = app_launch_key(pinned);
            if st.launching.is_bouncing(&key, now) {
                btn.add_css_class("launching");
            } else {
                btn.remove_css_class("launching");
            }
        }
    }
}

pub(crate) enum AppIconWidget {
    Image(Image),
    Vector(DrawingArea),
}

impl AppIconWidget {
    pub(crate) fn widget(&self) -> &gtk4::Widget {
        match self {
            AppIconWidget::Image(img) => img.upcast_ref(),
            AppIconWidget::Vector(area) => area.upcast_ref(),
        }
    }

    fn set_size(&self, size: i32) {
        match self {
            AppIconWidget::Image(img) => img.set_pixel_size(size),
            AppIconWidget::Vector(area) => {
                area.set_content_width(size);
                area.set_content_height(size);
            }
        }
    }
}

struct AppSlotWidgets {
    app: ResolvedApp,
    button: Button,
    dot: GtkBox,
    icon: AppIconWidget,
}

struct DockWidgets {
    css_provider: CssProvider,
    pill: GtkBox,
    pinned_box: GtkBox,
    pinned_slots: Rc<RefCell<Vec<AppSlotWidgets>>>,
    unpinned_sep: GtkBox,
    unpinned_box: GtkBox,
    unpinned_slots: Rc<RefCell<Vec<AppSlotWidgets>>>,
    apps_scroll: ScrolledWindow,
    actions_box: GtkBox,
    drawer_icon: Option<DrawingArea>,
    tray_icon: Option<DrawingArea>,
    back_button: Option<Button>,
    back_icon: Option<DrawingArea>,
    close_button: Option<Button>,
    close_icon: Option<DrawingArea>,
    last_layout: RefCell<EffectiveLayout>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowPresenceAction {
    NoChange,
    Reveal,
    ScheduleHide(u64),
}

#[derive(Debug, Clone)]
struct AutoHidePolicy {
    enabled: bool,
    delay_ms: u64,
    keep_visible_when_empty: bool,
    startup_hold: bool,
    pointer_inside: bool,
    pointer_down: bool,
    active_touches: u32,
    active_popovers: u32,
    has_windows: bool,
    ipc_connected: bool,
    hold_until_ms: i64,
    suppress_hold_until_next_press: bool,
}

impl AutoHidePolicy {
    fn new(config: &Config) -> Self {
        Self {
            enabled: config.auto_hide,
            delay_ms: config.auto_hide_delay_ms,
            keep_visible_when_empty: config.auto_hide_keep_visible_when_empty,
            startup_hold: config.auto_hide,
            pointer_inside: false,
            pointer_down: false,
            active_touches: 0,
            active_popovers: 0,
            has_windows: false,
            ipc_connected: false,
            hold_until_ms: 0,
            suppress_hold_until_next_press: false,
        }
    }

    fn is_interacting(&self) -> bool {
        self.pointer_inside
            || self.pointer_down
            || self.active_touches > 0
            || self.active_popovers > 0
    }

    fn should_stay_visible(&self) -> bool {
        if !self.enabled {
            return true;
        }
        if self.startup_hold || self.is_interacting() {
            return true;
        }
        if self.keep_visible_when_empty && self.ipc_connected && !self.has_windows {
            return true;
        }
        false
    }

    fn remaining_hold_ms(&self, now_ms: i64) -> u64 {
        if self.hold_until_ms > now_ms {
            (self.hold_until_ms - now_ms) as u64
        } else {
            0
        }
    }

    fn extend_hold(&mut self, now_ms: i64, duration_ms: u64) {
        let deadline = now_ms.saturating_add(duration_ms.min(i64::MAX as u64) as i64);
        if deadline > self.hold_until_ms {
            self.hold_until_ms = deadline;
        }
    }

    fn next_hide_delay_ms(&self, now_ms: i64, requested_ms: u64) -> Option<u64> {
        if !self.enabled || self.should_stay_visible() {
            return None;
        }
        Some(requested_ms.max(self.remaining_hold_ms(now_ms)))
    }

    fn on_touch_begin(&mut self, now_ms: i64) {
        self.suppress_hold_until_next_press = false;
        self.active_touches = self.active_touches.saturating_add(1);
        self.extend_hold(now_ms, self.delay_ms.max(TOUCH_AFTER_INTERACTION_MS));
    }

    fn on_touch_update(&mut self, now_ms: i64) {
        if !self.suppress_hold_until_next_press {
            self.extend_hold(now_ms, self.delay_ms.max(TOUCH_AFTER_INTERACTION_MS));
        }
    }

    fn on_touch_end(&mut self, now_ms: i64) -> Option<u64> {
        self.active_touches = self.active_touches.saturating_sub(1);
        if self.suppress_hold_until_next_press {
            self.suppress_hold_until_next_press = false;
            return None;
        }
        let hold = self.delay_ms.max(TOUCH_AFTER_INTERACTION_MS);
        self.extend_hold(now_ms, hold);
        self.next_hide_delay_ms(now_ms, hold)
    }

    fn on_button_press(&mut self) {
        self.suppress_hold_until_next_press = false;
        self.pointer_down = true;
    }

    fn on_button_release(&mut self, now_ms: i64) -> Option<u64> {
        self.pointer_down = false;
        if self.suppress_hold_until_next_press {
            self.suppress_hold_until_next_press = false;
            return None;
        }
        self.next_hide_delay_ms(now_ms, self.delay_ms)
    }

    fn on_pointer_enter(&mut self) {
        self.pointer_inside = true;
    }

    fn on_pointer_leave(&mut self, now_ms: i64) -> Option<u64> {
        self.pointer_inside = false;
        self.next_hide_delay_ms(now_ms, self.delay_ms)
    }

    fn on_interaction_pulse(&mut self, now_ms: i64, hold_ms: u64) -> Option<u64> {
        if self.suppress_hold_until_next_press {
            return None;
        }
        let hold = self.delay_ms.max(hold_ms);
        self.extend_hold(now_ms, hold);
        self.next_hide_delay_ms(now_ms, hold)
    }

    fn on_popover_opened(&mut self) {
        self.suppress_hold_until_next_press = false;
        // Popovers may take over the implicit pointer/touch grab from the dock.
        self.active_touches = 0;
        self.pointer_down = false;
        self.active_popovers = self.active_popovers.saturating_add(1);
    }

    fn on_popover_closed(&mut self, now_ms: i64) -> Option<u64> {
        self.active_popovers = self.active_popovers.saturating_sub(1);
        self.extend_hold(now_ms, self.delay_ms);
        self.next_hide_delay_ms(now_ms, self.delay_ms)
    }

    fn on_window_presence_change(
        &mut self,
        now_ms: i64,
        ipc_connected: bool,
        has_windows: bool,
    ) -> WindowPresenceAction {
        let changed = self.ipc_connected != ipc_connected || self.has_windows != has_windows;
        self.ipc_connected = ipc_connected;
        self.has_windows = has_windows;
        if !self.enabled || !changed {
            return WindowPresenceAction::NoChange;
        }
        if self.should_stay_visible() {
            WindowPresenceAction::Reveal
        } else if let Some(delay) = self.next_hide_delay_ms(now_ms, self.delay_ms) {
            WindowPresenceAction::ScheduleHide(delay)
        } else {
            WindowPresenceAction::NoChange
        }
    }

    fn on_explicit_hide(&mut self) -> bool {
        if !self.enabled || self.active_popovers > 0 {
            return false;
        }
        if self.keep_visible_when_empty && self.ipc_connected && !self.has_windows {
            return false;
        }
        self.pointer_inside = false;
        self.pointer_down = false;
        self.active_touches = 0;
        self.hold_until_ms = 0;
        self.suppress_hold_until_next_press = true;
        true
    }
}

fn now_ms() -> i64 {
    glib::monotonic_time() / 1000
}

struct AutoHideController {
    enabled: bool,
    delay_ms: u64,
    policy: RefCell<AutoHidePolicy>,
    revealer: Revealer,
    reveal_strip: GtkBox,
    pending_hide: RefCell<Option<glib::SourceId>>,
    defer_hide_strip: Cell<bool>,
}

impl AutoHideController {
    fn new(config: &Config, revealer: Revealer, reveal_strip: GtkBox) -> Rc<Self> {
        let controller = Rc::new(Self {
            enabled: config.auto_hide,
            delay_ms: config.auto_hide_delay_ms,
            policy: RefCell::new(AutoHidePolicy::new(config)),
            revealer,
            reveal_strip,
            pending_hide: RefCell::new(None),
            defer_hide_strip: Cell::new(false),
        });

        controller.revealer.set_reveal_child(true);
        controller.reveal_strip.set_visible(false);

        if controller.enabled {
            let weak_reveal = Rc::downgrade(&controller);
            controller
                .revealer
                .connect_child_revealed_notify(move |revealer| {
                    if let Some(ctrl) = weak_reveal.upgrade() {
                        if !revealer.reveals_child() && !revealer.is_child_revealed() {
                            ctrl.reveal_strip.set_visible(true);
                        }
                    }
                });

            let weak = Rc::downgrade(&controller);
            glib::timeout_add_local_once(Duration::from_millis(STARTUP_REVEAL_MS), move || {
                if let Some(ctrl) = weak.upgrade() {
                    ctrl.policy.borrow_mut().startup_hold = false;
                    ctrl.schedule_hide_if_idle(ctrl.delay_ms);
                }
            });
        }

        controller
    }

    fn cancel_pending_hide(&self) {
        if let Some(source_id) = self.pending_hide.borrow_mut().take() {
            source_id.remove();
        }
    }

    fn reveal(&self) {
        self.cancel_pending_hide();
        if !self.defer_hide_strip.get() {
            self.reveal_strip.set_visible(false);
        }
        self.revealer.set_reveal_child(true);
    }

    fn reveal_keeping_strip(self: &Rc<Self>) {
        self.defer_hide_strip.set(true);
        self.policy.borrow_mut().suppress_hold_until_next_press = false;
        self.policy
            .borrow_mut()
            .on_interaction_pulse(now_ms(), TOUCH_REVEAL_HOLD_MS);
        self.reveal();
    }

    fn finish_strip_reveal(self: &Rc<Self>) {
        self.defer_hide_strip.set(false);
        if self.revealer.reveals_child() {
            self.reveal_strip.set_visible(false);
        }
        let next = self
            .policy
            .borrow_mut()
            .on_interaction_pulse(now_ms(), TOUCH_REVEAL_HOLD_MS);
        if let Some(delay) = next {
            self.schedule_with_delay(delay);
        }
    }

    fn start_hide(&self) {
        self.revealer.set_reveal_child(false);
        if self.revealer.transition_duration() == 0 {
            self.reveal_strip.set_visible(true);
        }
    }

    fn hide_now(&self) {
        if self.policy.borrow_mut().on_explicit_hide() {
            self.cancel_pending_hide();
            self.start_hide();
        }
    }

    fn schedule_with_delay(self: &Rc<Self>, delay_ms: u64) {
        if !self.enabled {
            return;
        }
        self.cancel_pending_hide();
        let weak = Rc::downgrade(self);
        let source_id = glib::timeout_add_local_once(Duration::from_millis(delay_ms), move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.pending_hide.borrow_mut().take();
                let next_delay = {
                    let policy = ctrl.policy.borrow();
                    if policy.should_stay_visible() {
                        return;
                    }
                    let rem = policy.remaining_hold_ms(now_ms());
                    (rem > 0).then_some(rem)
                };
                if let Some(rem) = next_delay {
                    ctrl.schedule_with_delay(rem);
                } else {
                    ctrl.start_hide();
                }
            }
        });
        *self.pending_hide.borrow_mut() = Some(source_id);
    }

    fn schedule_hide_if_idle(self: &Rc<Self>, requested_ms: u64) {
        if !self.enabled {
            return;
        }
        let next = self
            .policy
            .borrow()
            .next_hide_delay_ms(now_ms(), requested_ms);
        match next {
            Some(delay) => self.schedule_with_delay(delay),
            None => self.reveal(),
        }
    }

    fn set_window_presence(self: &Rc<Self>, ipc_connected: bool, has_windows: bool) {
        let action = self.policy.borrow_mut().on_window_presence_change(
            now_ms(),
            ipc_connected,
            has_windows,
        );
        match action {
            WindowPresenceAction::NoChange => {}
            WindowPresenceAction::Reveal => self.reveal(),
            WindowPresenceAction::ScheduleHide(delay) => self.schedule_with_delay(delay),
        }
    }

    fn pointer_enter(&self) {
        self.policy.borrow_mut().on_pointer_enter();
        self.reveal();
    }

    fn pointer_leave(self: &Rc<Self>) {
        let next = self.policy.borrow_mut().on_pointer_leave(now_ms());
        if let Some(delay) = next {
            self.schedule_with_delay(delay);
        }
    }

    fn touch_begin(&self) {
        self.policy.borrow_mut().on_touch_begin(now_ms());
        self.reveal();
    }

    fn touch_update(&self) {
        self.policy.borrow_mut().on_touch_update(now_ms());
        if !self.policy.borrow().suppress_hold_until_next_press {
            self.reveal();
        }
    }

    fn touch_end(self: &Rc<Self>) {
        let next = self.policy.borrow_mut().on_touch_end(now_ms());
        if let Some(delay) = next {
            self.schedule_with_delay(delay);
        }
    }

    fn button_press(&self) {
        self.policy.borrow_mut().on_button_press();
        self.reveal();
    }

    fn button_release(self: &Rc<Self>) {
        let next = self.policy.borrow_mut().on_button_release(now_ms());
        if let Some(delay) = next {
            self.schedule_with_delay(delay);
        }
    }

    fn note_interaction_after_tap(self: &Rc<Self>) {
        if !self.enabled {
            return;
        }
        let pointer_inside = self.policy.borrow().pointer_inside;
        if pointer_inside {
            return;
        }
        let next = self
            .policy
            .borrow_mut()
            .on_interaction_pulse(now_ms(), TOUCH_AFTER_INTERACTION_MS);
        if let Some(delay) = next {
            self.reveal();
            self.schedule_with_delay(delay);
        }
    }

    fn note_scroll(self: &Rc<Self>) {
        if !self.enabled {
            return;
        }
        let next = self
            .policy
            .borrow_mut()
            .on_interaction_pulse(now_ms(), TOUCH_AFTER_INTERACTION_MS);
        if let Some(delay) = next {
            self.reveal();
            self.schedule_with_delay(delay);
        }
    }

    fn reveal_from_touch(self: &Rc<Self>) {
        self.policy.borrow_mut().suppress_hold_until_next_press = false;
        let next = self
            .policy
            .borrow_mut()
            .on_interaction_pulse(now_ms(), TOUCH_REVEAL_HOLD_MS);
        self.reveal();
        if let Some(delay) = next {
            self.schedule_with_delay(delay);
        }
    }

    fn popover_opened(&self) {
        self.policy.borrow_mut().on_popover_opened();
        self.reveal();
    }

    fn popover_closed(self: &Rc<Self>) {
        let next = self.policy.borrow_mut().on_popover_closed(now_ms());
        if let Some(delay) = next {
            self.schedule_with_delay(delay);
        }
    }
}

pub fn build_ui(
    app: &Application,
    config: Config,
    custom_css_path: Option<PathBuf>,
    base_config_path: PathBuf,
) {
    apply_icon_theme(&config);
    if let (Some(css_path), Some(display)) = (custom_css_path.as_deref(), gdk::Display::default()) {
        let user_provider = CssProvider::new();
        user_provider.load_from_path(css_path);
        gtk4::style_context_add_provider_for_display(
            &display,
            &user_provider,
            gtk4::STYLE_PROVIDER_PRIORITY_USER + 2,
        );
    }

    let stats_collector = Rc::new(RefCell::new(StatsCollector::new(&base_config_path)));
    let tray_manager = TrayManager::default();
    if config.enable_system_tray {
        tray_manager.start();
    }
    if config.stats_enabled {
        let (stats_tx, stats_rx) = async_channel::unbounded::<stats_ipc::PendingIpcRequest>();
        stats_ipc::spawn_server(stats_tx);
        let collector_ipc = Rc::clone(&stats_collector);
        glib::spawn_future_local(async move {
            while let Ok(pending) = stats_rx.recv().await {
                let vars = collector_ipc.borrow_mut().collect();
                let resp = match pending.request {
                    IpcRequest::State => match serde_json::to_value(&vars) {
                        Ok(val) => IpcResponse {
                            ok: true,
                            value: Some(val),
                            error: None,
                        },
                        Err(err) => IpcResponse {
                            ok: false,
                            value: None,
                            error: Some(format!("failed to serialize state: {err}")),
                        },
                    },
                    IpcRequest::Get { ref var } => match vars.get_value(var) {
                        Ok(val) => IpcResponse {
                            ok: true,
                            value: Some(val),
                            error: None,
                        },
                        Err(err) => IpcResponse {
                            ok: false,
                            value: None,
                            error: Some(err),
                        },
                    },
                };
                let _ = pending.reply.send(resp);
            }
        });
    }

    let entries = desktop::scan_desktop_entries(&desktop::xdg_application_dirs());
    let shared = Rc::new(RefCell::new(SharedContext {
        app: app.clone(),
        base_config: config,
        base_config_path,
        desktop_entries: entries,
        tracker: WindowTracker::default(),
        ipc_connected: false,
        stats_collector,
        tray_manager,
        next_scope_id: 0,
        instances: HashMap::new(),
    }));

    reconcile_monitors(&shared);

    // React dynamically to monitor hot-plug, rotation, or scale changes.
    if let Some(display) = gdk::Display::default() {
        let watched_monitors = Rc::new(RefCell::new(HashSet::<usize>::new()));
        let attach_geometry_watchers = {
            let watched = Rc::clone(&watched_monitors);
            let shared_w = Rc::clone(&shared);
            move || {
                let Some(disp) = gdk::Display::default() else {
                    return;
                };
                let monitors = disp.monitors();
                for idx in 0..monitors.n_items() {
                    if let Some(obj) = monitors.item(idx) {
                        if let Ok(monitor) = obj.downcast::<gdk::Monitor>() {
                            let ptr = monitor.as_ptr() as usize;
                            if watched.borrow_mut().insert(ptr) {
                                let shared_g = Rc::clone(&shared_w);
                                monitor.connect_geometry_notify(move |_| {
                                    let targets: Vec<Rc<DockInstance>> = {
                                        let ctx = shared_g.borrow();
                                        ctx.instances
                                            .get(&ptr)
                                            .cloned()
                                            .into_iter()
                                            .chain(ctx.instances.get(&0).cloned())
                                            .collect()
                                    };
                                    for inst in targets {
                                        apply_responsive_layout(&inst.state, &inst.widgets);
                                    }
                                });
                            }
                        }
                    }
                }
            }
        };
        attach_geometry_watchers();

        let shared_m = Rc::clone(&shared);
        display.monitors().connect_items_changed(move |_, _, _, _| {
            reconcile_monitors(&shared_m);
            attach_geometry_watchers();
            let instances: Vec<Rc<DockInstance>> =
                shared_m.borrow().instances.values().cloned().collect();
            for inst in instances {
                apply_responsive_layout(&inst.state, &inst.widgets);
            }
        });
    }

    // React to system dark/light preference changes for instances with theme = "auto".
    if let Some(settings) = Settings::default() {
        let shared_s = Rc::clone(&shared);
        settings.connect_gtk_application_prefer_dark_theme_notify(move |s| {
            let instances: Vec<Rc<DockInstance>> =
                shared_s.borrow().instances.values().cloned().collect();
            for inst in instances {
                let st = inst.state.borrow();
                if st.config.theme != ThemeMode::Auto {
                    continue;
                }
                let is_dark =
                    style::resolve_is_dark(&st.config, s.is_gtk_application_prefer_dark_theme());
                let layout = inst.widgets.last_layout.borrow();
                inst.widgets
                    .css_provider
                    .load_from_string(&style::generate_css(
                        &st.config,
                        is_dark,
                        &layout,
                        &st.scope_class,
                    ));
            }
        });
    }

    // Start one resilient niri IPC EventStream thread shared by all dock instances.
    let (tx, rx) = async_channel::unbounded::<IpcMessage>();
    niri::spawn_event_listener(niri::niri_socket_path(), tx);

    let shared_ipc = Rc::clone(&shared);
    let logged_disconnect = Cell::new(false);
    glib::spawn_future_local(async move {
        while let Ok(msg) = rx.recv().await {
            let (instances, connected, tracker_snapshot, just_connected) = {
                let mut ctx = shared_ipc.borrow_mut();
                let mut just_connected = false;
                match msg {
                    IpcMessage::Connected => {
                        logged_disconnect.set(false);
                        ctx.ipc_connected = true;
                        just_connected = true;
                    }
                    IpcMessage::Disconnected(reason) => {
                        if !logged_disconnect.replace(true) {
                            eprintln!("idock: niri IPC disconnected: {reason}");
                        }
                        ctx.ipc_connected = false;
                    }
                    IpcMessage::Event(event) => {
                        ctx.tracker.apply(event);
                    }
                }
                (
                    ctx.instances.values().cloned().collect::<Vec<_>>(),
                    ctx.ipc_connected,
                    ctx.tracker.clone(),
                    just_connected,
                )
            };

            for inst in instances {
                {
                    let mut st = inst.state.borrow_mut();
                    st.ipc_connected = connected;
                    st.tracker = tracker_snapshot.clone();
                }
                if just_connected {
                    apply_responsive_layout(&inst.state, &inst.widgets);
                }
                refresh_ui(&inst.state, &inst.widgets, &inst.auto_hide);
            }
        }
    });
}

fn resolve_target_monitors(base_config: &Config) -> (Vec<(usize, Option<gdk::Monitor>)>, bool) {
    let selection = base_config.target_monitor_specs();
    let Some(display) = gdk::Display::default() else {
        return (vec![(0, None)], false);
    };
    let is_wayland = display.backend().is_wayland();
    if !is_wayland || !gtk4_layer_shell::is_supported() {
        return (vec![(0, None)], false);
    }

    let monitors = display.monitors();
    let mut matched = Vec::new();
    let mut seen = HashSet::new();
    let mut missing = Vec::new();

    match selection {
        MonitorSelection::Default => {
            return (vec![(0, None)], true);
        }
        MonitorSelection::All => {
            for idx in 0..monitors.n_items() {
                if let Some(obj) = monitors.item(idx) {
                    if let Ok(mon) = obj.downcast::<gdk::Monitor>() {
                        let key = mon.as_ptr() as usize;
                        if seen.insert(key) {
                            matched.push((key, Some(mon)));
                        }
                    }
                }
            }
        }
        MonitorSelection::List(specs) => {
            for spec in specs {
                if let Some(mon) = find_monitor(&spec) {
                    let key = mon.as_ptr() as usize;
                    if seen.insert(key) {
                        matched.push((key, Some(mon)));
                    }
                } else {
                    missing.push(spec);
                }
            }
        }
    }

    if !missing.is_empty() {
        eprintln!(
            "idock: warning: monitor(s) not found: {} (run `idock --list-monitors` to see names)",
            missing.join(", ")
        );
    }
    if matched.is_empty() {
        matched.push((0, None));
    }
    (matched, true)
}

fn reconcile_monitors(shared: &Rc<RefCell<SharedContext>>) {
    let (base_config, targets, layer_shell_active, base_path, entries, tracker, ipc_connected) = {
        let ctx = shared.borrow();
        let (targets, layer_shell_active) = resolve_target_monitors(&ctx.base_config);
        (
            ctx.base_config.clone(),
            targets,
            layer_shell_active,
            ctx.base_config_path.clone(),
            ctx.desktop_entries.clone(),
            ctx.tracker.clone(),
            ctx.ipc_connected,
        )
    };

    let desired_keys: HashSet<usize> = targets.iter().map(|(k, _)| *k).collect();
    let removed: Vec<Rc<DockInstance>> = {
        let mut ctx = shared.borrow_mut();
        let stale_keys: Vec<usize> = ctx
            .instances
            .keys()
            .copied()
            .filter(|k| !desired_keys.contains(k))
            .collect();
        stale_keys
            .into_iter()
            .filter_map(|k| ctx.instances.remove(&k))
            .collect()
    };
    for inst in removed {
        inst.close();
    }

    for (key, target_mon) in targets {
        let already_exists = shared.borrow().instances.contains_key(&key);
        if already_exists {
            continue;
        }
        let scope_class = {
            let mut ctx = shared.borrow_mut();
            let id = ctx.next_scope_id;
            ctx.next_scope_id = ctx.next_scope_id.saturating_add(1);
            format!("idock-mon-{id}")
        };
        let app = shared.borrow().app.clone();
        let (conn, model, desc) = target_mon
            .as_ref()
            .map(|m| {
                (
                    m.connector().map(|s| s.to_string()),
                    m.model().map(|s| s.to_string()),
                    m.description().map(|s| s.to_string()),
                )
            })
            .unwrap_or((None, None, None));

        let inst_config = match base_config.resolve_for_monitor(
            conn.as_deref(),
            model.as_deref(),
            desc.as_deref(),
            Some(&base_path),
        ) {
            Ok(cfg) => cfg,
            Err(err) => {
                eprintln!("idock: warning: {err}; falling back to main config for this monitor");
                base_config.clone()
            }
        };

        let (stats_collector, tray_manager) = {
            let ctx = shared.borrow();
            (Rc::clone(&ctx.stats_collector), ctx.tray_manager.clone())
        };
        let inst = spawn_dock_instance(
            &app,
            inst_config,
            scope_class,
            target_mon,
            layer_shell_active,
            entries.clone(),
            tracker.clone(),
            ipc_connected,
            stats_collector,
            tray_manager,
        );
        shared.borrow_mut().instances.insert(key, inst);
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_dock_instance(
    app: &Application,
    config: Config,
    scope_class: String,
    target_monitor: Option<gdk::Monitor>,
    layer_shell_active: bool,
    entries: HashMap<String, DesktopEntry>,
    tracker: WindowTracker,
    ipc_connected: bool,
    stats_collector: Rc<RefCell<StatsCollector>>,
    tray_manager: TrayManager,
) -> Rc<DockInstance> {
    let pinned_apps = desktop::resolve_pinned_apps(&config.pinned, &entries);
    let initial_width = resolve_available_width(&config, target_monitor.as_ref());
    let initial_layout = style::compute_layout(&config, initial_width, pinned_apps.len());
    let css_provider = install_css(&config, &initial_layout, &scope_class);

    let window = ApplicationWindow::builder()
        .application(app)
        .title("idock")
        .decorated(false)
        .resizable(false)
        .default_width(1)
        .default_height(1)
        .build();
    window.add_css_class("idock-window");
    window.add_css_class(&scope_class);

    if layer_shell_active {
        window.init_layer_shell();
        window.set_namespace(Some("idock"));
        let layer = match config.layer {
            LayerMode::Top => Layer::Top,
            LayerMode::Overlay => Layer::Overlay,
        };
        window.set_layer(layer);
        // Anchor strictly bottom-center so compositors never pin one side edge.
        window.set_anchor(Edge::Bottom, true);
        window.set_anchor(Edge::Left, false);
        window.set_anchor(Edge::Right, false);
        window.set_anchor(Edge::Top, false);
        // Never steal keyboard focus so Close Active Window and Back act on the active app.
        window.set_keyboard_mode(KeyboardMode::None);

        if config.exclusive_zone && !config.auto_hide {
            window.auto_exclusive_zone_enable();
        } else {
            window.set_exclusive_zone(0);
        }

        if let Some(ref mon) = target_monitor {
            window.set_monitor(Some(mon));
        } else {
            apply_configured_monitor(&window, config.monitor.as_deref(), false);
        }
    } else {
        eprintln!(
            "idock: note: compositor does not support wlr-layer-shell; opening as normal window"
        );
    }

    let root = GtkBox::new(Orientation::Vertical, 0);
    root.add_css_class("idock-root");
    root.set_halign(Align::Center);
    root.set_valign(Align::End);

    let revealer = Revealer::new();
    revealer.set_transition_type(RevealerTransitionType::SlideUp);
    revealer.set_transition_duration((config.animation_duration_ms * 2).clamp(120, 480) as u32);
    revealer.set_valign(Align::End);
    revealer.set_halign(Align::Center);

    let reveal_strip = GtkBox::new(Orientation::Vertical, 0);
    reveal_strip.add_css_class("idock-reveal-strip");
    reveal_strip.set_halign(Align::Center);
    reveal_strip.set_valign(Align::End);
    if config.auto_hide_show_handle {
        let handle = GtkBox::new(Orientation::Horizontal, 0);
        handle.add_css_class("idock-reveal-handle");
        handle.set_halign(Align::Center);
        handle.set_valign(Align::End);
        reveal_strip.append(&handle);
    }

    let auto_hide = AutoHideController::new(&config, revealer.clone(), reveal_strip.clone());

    let outer = GtkBox::new(Orientation::Horizontal, 0);
    outer.add_css_class("idock-outer");
    outer.set_halign(Align::Center);
    outer.set_valign(Align::End);

    let pill = GtkBox::new(Orientation::Horizontal, initial_layout.item_spacing);
    pill.add_css_class("idock-pill");
    pill.set_valign(Align::End);

    let state = Rc::new(RefCell::new(DockState {
        config: config.clone(),
        scope_class: scope_class.clone(),
        target_monitor,
        desktop_entries: entries,
        pinned_apps: pinned_apps.clone(),
        tracker,
        ipc_connected,
        unpinned_signature: Vec::new(),
        launching: LaunchBounceTracker::default(),
        pinned_buttons: Vec::new(),
    }));

    // Left (scrollable on narrow screens): pinned apps + optional unpinned running apps
    let apps_inner = GtkBox::new(Orientation::Horizontal, initial_layout.item_spacing);
    apps_inner.add_css_class("idock-apps-inner");
    apps_inner.set_valign(Align::Center);

    let pinned_box = GtkBox::new(Orientation::Horizontal, initial_layout.item_spacing);
    pinned_box.set_valign(Align::Center);
    let mut pinned_slots = Vec::with_capacity(pinned_apps.len());
    for resolved in &pinned_apps {
        let slot = create_app_slot(
            resolved,
            &config,
            initial_layout.icon_size,
            &state,
            &auto_hide,
        );
        state
            .borrow_mut()
            .pinned_buttons
            .push((resolved.clone(), slot.button.downgrade()));
        pinned_box.append(&slot.container);
        pinned_slots.push(AppSlotWidgets {
            app: resolved.clone(),
            button: slot.button,
            dot: slot.dot,
            icon: slot.icon,
        });
    }
    apps_inner.append(&pinned_box);

    // Optional middle: unpinned running applications
    let unpinned_sep = create_separator();
    unpinned_sep.set_visible(false);
    apps_inner.append(&unpinned_sep);

    let unpinned_box = GtkBox::new(Orientation::Horizontal, initial_layout.item_spacing);
    unpinned_box.set_valign(Align::Center);
    unpinned_box.set_visible(false);
    apps_inner.append(&unpinned_box);

    let apps_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::External)
        .vscrollbar_policy(PolicyType::Never)
        .propagate_natural_width(true)
        .propagate_natural_height(true)
        .kinetic_scrolling(true)
        .overlay_scrolling(true)
        .has_frame(false)
        .min_content_width(initial_layout.apps_min_width)
        .max_content_width(initial_layout.apps_max_width)
        .min_content_height(initial_layout.apps_min_height)
        .child(&apps_inner)
        .build();
    apps_scroll.add_css_class("idock-apps-scroll");
    apps_scroll.set_valign(Align::Center);
    apps_scroll.set_visible(!pinned_apps.is_empty());
    pill.append(&apps_scroll);

    // Right: App Drawer, System & Tray, Back, and Close Active Window action buttons
    let has_actions = config.show_app_drawer
        || config.show_tray_button
        || config.show_back_button
        || config.show_close_button;
    if has_actions && (!pinned_apps.is_empty() || config.show_unpinned_running) {
        pill.append(&create_separator());
    }

    let actions_box = GtkBox::new(Orientation::Horizontal, initial_layout.item_spacing.max(4));
    actions_box.add_css_class("idock-actions-box");
    actions_box.set_valign(Align::Center);

    let icon_draw_size = initial_layout.action_icon_size;
    let app_drawer = AppDrawer::default();
    let tray_popup = TrayPopup::default();

    let drawer_icon = if config.show_app_drawer {
        let btn = Button::new();
        btn.add_css_class("idock-action-btn");
        btn.add_css_class("idock-drawer-btn");
        btn.add_css_class("circular");
        btn.set_halign(Align::Center);
        btn.set_valign(Align::Center);
        btn.set_focusable(false);
        let icon = create_vector_icon(icon_draw_size, draw_drawer_icon);
        btn.set_child(Some(&icon));
        set_tooltip_enabled(
            &btn,
            Some("App Drawer"),
            config.show_tooltips && !config.touch_mode,
        );
        let app_handle = app.clone();
        let drawer_ref = app_drawer.clone();
        let state_ref = Rc::clone(&state);
        let hide_ref = Rc::clone(&auto_hide);
        btn.connect_clicked(move |_| {
            let (cfg, target_mon, avail, scope) = {
                let st = state_ref.borrow();
                (
                    st.config.clone(),
                    st.target_monitor.clone(),
                    resolve_available_width(&st.config, st.target_monitor.as_ref()),
                    st.scope_class.clone(),
                )
            };
            let hide_open = Rc::clone(&hide_ref);
            let hide_close = Rc::clone(&hide_ref);
            let state_launch = Rc::clone(&state_ref);
            drawer_ref.toggle(
                &app_handle,
                &cfg,
                target_mon.as_ref(),
                avail,
                &scope,
                move || hide_open.popover_opened(),
                move || hide_close.popover_closed(),
                move |launched| start_launch_bounce_if_pinned(&state_launch, launched),
            );
        });
        actions_box.append(&btn);
        Some(icon)
    } else {
        None
    };

    let tray_icon =
        if config.show_tray_button && (config.stats_enabled || config.enable_system_tray) {
            let btn = Button::new();
            btn.add_css_class("idock-action-btn");
            btn.add_css_class("idock-tray-btn");
            btn.add_css_class("circular");
            btn.set_halign(Align::Center);
            btn.set_valign(Align::Center);
            btn.set_focusable(false);
            let icon = create_vector_icon(icon_draw_size, draw_tray_icon);
            btn.set_child(Some(&icon));
            set_tooltip_enabled(
                &btn,
                Some("System & Tray"),
                config.show_tooltips && !config.touch_mode,
            );

            let btn_att = btn.downgrade();
            let mgr_att = tray_manager.clone();
            let update_attention = move || {
                if let Some(b) = btn_att.upgrade() {
                    if mgr_att.has_attention() {
                        b.add_css_class("has-attention");
                    } else {
                        b.remove_css_class("has-attention");
                    }
                }
            };
            update_attention();
            tray_manager.add_listener(update_attention);

            let app_tray = app.clone();
            let popup_ref = tray_popup.clone();
            let state_ref = Rc::clone(&state);
            let hide_ref = Rc::clone(&auto_hide);
            let collector_ref = Rc::clone(&stats_collector);
            let mgr_ref = tray_manager.clone();
            let btn_weak = btn.downgrade();
            btn.connect_clicked(move |_| {
                let Some(anchor) = btn_weak.upgrade() else {
                    return;
                };
                let (cfg, scope, target_mon, avail) = {
                    let st = state_ref.borrow();
                    (
                        st.config.clone(),
                        st.scope_class.clone(),
                        st.target_monitor.clone(),
                        resolve_available_width(&st.config, st.target_monitor.as_ref()),
                    )
                };
                let hide_open = Rc::clone(&hide_ref);
                let hide_close = Rc::clone(&hide_ref);
                popup_ref.toggle(
                    &app_tray,
                    &anchor,
                    &cfg,
                    target_mon.as_ref(),
                    &scope,
                    avail,
                    Rc::clone(&collector_ref),
                    mgr_ref.clone(),
                    move || hide_open.popover_opened(),
                    move || hide_close.popover_closed(),
                );
            });
            actions_box.append(&btn);
            Some(icon)
        } else {
            None
        };

    let (back_button, back_icon) = if config.show_back_button {
        let btn = Button::new();
        btn.add_css_class("idock-action-btn");
        btn.add_css_class("idock-back-btn");
        btn.add_css_class("circular");
        btn.set_halign(Align::Center);
        btn.set_valign(Align::Center);
        btn.set_focusable(false);
        let icon = create_vector_icon(icon_draw_size, draw_back_icon);
        btn.set_child(Some(&icon));
        wire_action_button(
            &btn,
            ButtonSlot::Back,
            &config,
            app,
            &app_drawer,
            &state,
            &auto_hide,
        );
        actions_box.append(&btn);
        (Some(btn), Some(icon))
    } else {
        (None, None)
    };

    let (close_button, close_icon) = if config.show_close_button {
        let btn = Button::new();
        btn.add_css_class("idock-action-btn");
        btn.add_css_class("idock-close-btn");
        btn.add_css_class("circular");
        btn.set_halign(Align::Center);
        btn.set_valign(Align::Center);
        btn.set_focusable(false);
        let icon = create_vector_icon(icon_draw_size, draw_close_icon);
        btn.set_child(Some(&icon));
        wire_action_button(
            &btn,
            ButtonSlot::Close,
            &config,
            app,
            &app_drawer,
            &state,
            &auto_hide,
        );
        actions_box.append(&btn);
        (Some(btn), Some(icon))
    } else {
        (None, None)
    };

    if has_actions {
        pill.append(&actions_box);
    }

    outer.append(&pill);
    revealer.set_child(Some(&outer));
    root.append(&revealer);
    root.append(&reveal_strip);
    window.set_child(Some(&root));

    // Auto-hide pointer hover, active touch/press tracking, scroll tracking & swipe gestures.
    if config.auto_hide {
        let dock_motion = EventControllerMotion::new();
        dock_motion.set_propagation_phase(PropagationPhase::Capture);
        let hide_enter = Rc::clone(&auto_hide);
        dock_motion.connect_enter(move |_, _, _| {
            hide_enter.pointer_enter();
        });
        let hide_leave = Rc::clone(&auto_hide);
        dock_motion.connect_leave(move |_| {
            hide_leave.pointer_leave();
        });
        outer.add_controller(dock_motion);

        // Track active touch sequences, mouse presses, and scroll events in capture phase
        // without consuming them so child buttons, long-press menus, and scroll keep working.
        let dock_events = EventControllerLegacy::new();
        dock_events.set_propagation_phase(PropagationPhase::Capture);
        let hide_events = Rc::clone(&auto_hide);
        dock_events.connect_event(move |_, event| {
            match event.event_type() {
                gdk::EventType::TouchBegin => hide_events.touch_begin(),
                gdk::EventType::TouchUpdate => hide_events.touch_update(),
                gdk::EventType::TouchEnd | gdk::EventType::TouchCancel => hide_events.touch_end(),
                gdk::EventType::ButtonPress if !event.is_pointer_emulated() => {
                    hide_events.button_press();
                }
                gdk::EventType::ButtonRelease if !event.is_pointer_emulated() => {
                    hide_events.button_release();
                }
                gdk::EventType::Scroll => hide_events.note_scroll(),
                _ => {}
            }
            glib::Propagation::Proceed
        });
        outer.add_controller(dock_events);

        // Extend hold whenever the user scrolls through the pinned app strip.
        let hide_scroll = Rc::clone(&auto_hide);
        apps_scroll.hadjustment().connect_value_changed(move |_| {
            hide_scroll.note_scroll();
        });

        let strip_motion = EventControllerMotion::new();
        strip_motion.set_propagation_phase(PropagationPhase::Capture);
        let hide_strip_enter = Rc::clone(&auto_hide);
        strip_motion.connect_enter(move |_, _, _| {
            hide_strip_enter.pointer_enter();
        });
        let hide_strip_leave = Rc::clone(&auto_hide);
        strip_motion.connect_leave(move |_| {
            hide_strip_leave.pointer_leave();
        });
        reveal_strip.add_controller(strip_motion);

        // Tap bottom edge strip / home bar to reveal on touchscreens.
        let strip_tap = GestureClick::new();
        let hide_tap = Rc::clone(&auto_hide);
        strip_tap.connect_pressed(move |_, _, _, _| {
            hide_tap.reveal_from_touch();
        });
        reveal_strip.add_controller(strip_tap);

        // Swipe up on bottom edge handle to reveal (continuing upward triggers niri overview).
        if config.touch_mode {
            let swipe_up = GestureDrag::new();
            let hide_swipe_up = Rc::clone(&auto_hide);
            let state_swipe_up = Rc::clone(&state);
            let revealed = Rc::new(Cell::new(false));
            let overview_fired = Rc::new(Cell::new(false));

            let rev_begin = Rc::clone(&revealed);
            let fire_begin = Rc::clone(&overview_fired);
            swipe_up.connect_drag_begin(move |_, _, _| {
                rev_begin.set(false);
                fire_begin.set(false);
            });

            let rev_upd = Rc::clone(&revealed);
            let fire_upd = Rc::clone(&overview_fired);
            swipe_up.connect_drag_update(move |gesture, offset_x, offset_y| {
                if !rev_upd.get()
                    && offset_y <= SWIPE_UP_THRESHOLD
                    && offset_y.abs() > offset_x.abs() * 1.2
                {
                    hide_swipe_up.reveal_keeping_strip();
                    rev_upd.set(true);
                }

                let (overview_on, threshold) = {
                    let st = state_swipe_up.borrow();
                    let h = resolve_available_height(&st.config, st.target_monitor.as_ref());
                    (
                        st.config.swipe_up_overview,
                        compute_swipe_overview_threshold(&st.config, h),
                    )
                };
                if overview_on
                    && should_trigger_swipe_overview(offset_x, offset_y, threshold, fire_upd.get())
                {
                    fire_upd.set(true);
                    let _ = gesture.set_state(gtk4::EventSequenceState::Claimed);
                    actions::toggle_overview();
                }
            });

            let hide_end = Rc::clone(&auto_hide);
            let rev_end = Rc::clone(&revealed);
            let fire_end = Rc::clone(&overview_fired);
            swipe_up.connect_drag_end(move |_, _, _| {
                if rev_end.replace(false) {
                    hide_end.finish_strip_reveal();
                }
                fire_end.set(false);
            });

            let hide_cancel = Rc::clone(&auto_hide);
            let rev_cancel = Rc::clone(&revealed);
            let fire_cancel = Rc::clone(&overview_fired);
            swipe_up.connect_cancel(move |_, _| {
                if rev_cancel.replace(false) {
                    hide_cancel.finish_strip_reveal();
                }
                fire_cancel.set(false);
            });

            reveal_strip.add_controller(swipe_up);
        }
    }

    // Swipe up on the visible dock pill triggers niri ToggleOverview (works with or without auto-hide);
    // vertical swipe down hides the dock when auto-hide is enabled.
    if config.touch_mode && (config.swipe_up_overview || config.auto_hide) {
        let pill_drag = GestureDrag::new();
        pill_drag.set_propagation_phase(PropagationPhase::Capture);
        let handled = Rc::new(Cell::new(false));
        let handled_begin = Rc::clone(&handled);
        pill_drag.connect_drag_begin(move |_, _, _| {
            handled_begin.set(false);
        });

        let state_drag = Rc::clone(&state);
        let hide_drag = Rc::clone(&auto_hide);
        let handled_upd = Rc::clone(&handled);
        pill_drag.connect_drag_update(move |gesture, offset_x, offset_y| {
            if handled_upd.get() {
                return;
            }
            let (overview_on, auto_hide_on, threshold) = {
                let st = state_drag.borrow();
                let h = resolve_available_height(&st.config, st.target_monitor.as_ref());
                (
                    st.config.swipe_up_overview,
                    st.config.auto_hide,
                    compute_swipe_overview_threshold(&st.config, h),
                )
            };
            if overview_on && should_trigger_swipe_overview(offset_x, offset_y, threshold, false) {
                handled_upd.set(true);
                let _ = gesture.set_state(gtk4::EventSequenceState::Claimed);
                actions::toggle_overview();
                return;
            }
            // Require clearly vertical downward motion so horizontal icon scrolling never hides.
            if auto_hide_on
                && offset_y >= SWIPE_DOWN_THRESHOLD
                && offset_y.abs() > offset_x.abs() * 1.4
            {
                handled_upd.set(true);
                let _ = gesture.set_state(gtk4::EventSequenceState::Claimed);
                hide_drag.hide_now();
            }
        });

        let handled_end = Rc::clone(&handled);
        pill_drag.connect_drag_end(move |_, _, _| {
            handled_end.set(false);
        });
        let handled_cancel = Rc::clone(&handled);
        pill_drag.connect_cancel(move |_, _| {
            handled_cancel.set(false);
        });
        pill.add_controller(pill_drag);
    }

    let widgets = Rc::new(DockWidgets {
        css_provider,
        pill,
        pinned_box,
        pinned_slots: Rc::new(RefCell::new(pinned_slots)),
        unpinned_sep,
        unpinned_box,
        unpinned_slots: Rc::new(RefCell::new(Vec::new())),
        apps_scroll,
        actions_box,
        drawer_icon,
        tray_icon,
        back_button,
        back_icon,
        close_button,
        close_icon,
        last_layout: RefCell::new(initial_layout),
    });

    refresh_ui(&state, &widgets, &auto_hide);
    window.present();
    apply_responsive_layout(&state, &widgets);

    Rc::new(DockInstance {
        window,
        app_drawer,
        tray_popup,
        state,
        widgets,
        auto_hide,
    })
}

fn apply_responsive_layout(state: &Rc<RefCell<DockState>>, widgets: &Rc<DockWidgets>) {
    let (config, scope_class, target_monitor, pinned_count, unpinned_count) = {
        let st = state.borrow();
        let extra = if st.config.show_unpinned_running {
            widgets.unpinned_slots.borrow().len()
        } else {
            0
        };
        (
            st.config.clone(),
            st.scope_class.clone(),
            st.target_monitor.clone(),
            widgets.pinned_slots.borrow().len(),
            extra,
        )
    };
    let app_count = pinned_count + unpinned_count;
    let avail = resolve_available_width(&config, target_monitor.as_ref());
    let mut new_layout = style::compute_layout(&config, avail, app_count);
    if pinned_count > 0 && unpinned_count > 0 {
        new_layout.apps_min_width = (new_layout.apps_natural_width(app_count)
            + new_layout.sep_width(true))
        .min(new_layout.apps_max_width);
    }

    {
        let mut last = widgets.last_layout.borrow_mut();
        if *last == new_layout {
            return;
        }
        *last = new_layout.clone();
    }

    let prefer_dark = Settings::default()
        .map(|s| s.is_gtk_application_prefer_dark_theme())
        .unwrap_or(true);
    let is_dark = style::resolve_is_dark(&config, prefer_dark);
    widgets.css_provider.load_from_string(&style::generate_css(
        &config,
        is_dark,
        &new_layout,
        &scope_class,
    ));

    widgets.pill.set_spacing(new_layout.item_spacing);
    widgets.pinned_box.set_spacing(new_layout.item_spacing);
    widgets.unpinned_box.set_spacing(new_layout.item_spacing);
    widgets
        .actions_box
        .set_spacing(new_layout.item_spacing.max(4));
    widgets.apps_scroll.set_visible(app_count > 0);
    widgets
        .apps_scroll
        .set_min_content_width(new_layout.apps_min_width);
    widgets
        .apps_scroll
        .set_max_content_width(new_layout.apps_max_width);
    widgets
        .apps_scroll
        .set_min_content_height(new_layout.apps_min_height);

    for slot in widgets.pinned_slots.borrow().iter() {
        slot.icon.set_size(new_layout.icon_size);
    }
    for slot in widgets.unpinned_slots.borrow().iter() {
        slot.icon.set_size(new_layout.icon_size);
    }
    if let Some(ref icon) = widgets.drawer_icon {
        icon.set_content_width(new_layout.action_icon_size);
        icon.set_content_height(new_layout.action_icon_size);
    }
    if let Some(ref icon) = widgets.tray_icon {
        icon.set_content_width(new_layout.action_icon_size);
        icon.set_content_height(new_layout.action_icon_size);
    }
    if let Some(ref icon) = widgets.back_icon {
        icon.set_content_width(new_layout.action_icon_size);
        icon.set_content_height(new_layout.action_icon_size);
    }
    if let Some(ref icon) = widgets.close_icon {
        icon.set_content_width(new_layout.action_icon_size);
        icon.set_content_height(new_layout.action_icon_size);
    }
}

fn resolve_monitor_logical_size(
    config: &Config,
    target_monitor: Option<&gdk::Monitor>,
) -> Option<(i32, i32)> {
    if let Some(mon) = target_monitor {
        let geo = mon.geometry();
        if geo.width() > 0 && geo.height() > 0 {
            return Some((geo.width(), geo.height()));
        }
    }

    if let Some(display) = gdk::Display::default() {
        let monitor = config
            .monitor
            .as_deref()
            .and_then(find_monitor)
            .or_else(|| display.monitors().item(0).and_then(|o| o.downcast().ok()));
        if let Some(mon) = monitor {
            let geo = mon.geometry();
            if geo.width() > 0 && geo.height() > 0 {
                return Some((geo.width(), geo.height()));
            }
        }
    }

    // Fallback: query niri Outputs IPC if GTK hasn't reported geometry yet at startup.
    let socket = niri::niri_socket_path()?;
    let outputs = niri::list_outputs(&socket).ok()?;
    let matched = if let Some(spec) = config.monitor.as_deref() {
        let spec_lower = spec.to_ascii_lowercase();
        outputs
            .iter()
            .find(|o| o.name.eq_ignore_ascii_case(spec))
            .or_else(|| {
                outputs.iter().find(|o| {
                    o.model
                        .as_deref()
                        .map(|m| m.to_ascii_lowercase().contains(&spec_lower))
                        .unwrap_or(false)
                })
            })
    } else {
        outputs.first()
    };
    matched
        .and_then(|o| o.logical_size)
        .map(|(w, h)| (w as i32, h as i32))
        .filter(|(w, h)| *w > 0 && *h > 0)
}

fn resolve_available_width(config: &Config, target_monitor: Option<&gdk::Monitor>) -> Option<i32> {
    resolve_monitor_logical_size(config, target_monitor).map(|(w, _)| w)
}

fn resolve_available_height(config: &Config, target_monitor: Option<&gdk::Monitor>) -> Option<i32> {
    resolve_monitor_logical_size(config, target_monitor).map(|(_, h)| h)
}

fn compute_swipe_overview_threshold(config: &Config, screen_height: Option<i32>) -> f64 {
    if let Some(px) = config.swipe_up_overview_distance {
        return f64::from(px.clamp(40, 2000));
    }
    let h = f64::from(screen_height.unwrap_or(667).max(160));
    h * config.swipe_up_overview_ratio.clamp(0.1, 0.95)
}

fn should_trigger_swipe_overview(
    offset_x: f64,
    offset_y: f64,
    threshold: f64,
    already_triggered: bool,
) -> bool {
    !already_triggered && offset_y <= -threshold && offset_y.abs() > offset_x.abs() * 1.2
}

pub(crate) fn apply_configured_monitor(
    window: &ApplicationWindow,
    monitor_spec: Option<&str>,
    warn_if_missing: bool,
) {
    let Some(spec) = monitor_spec.map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };
    if let Some(monitor) = find_monitor(spec) {
        window.set_monitor(Some(&monitor));
    } else if warn_if_missing {
        eprintln!(
            "idock: warning: monitor '{spec}' not found; letting compositor place dock (run `idock --list-monitors` to see names)"
        );
    }
}

struct CreatedSlot {
    container: GtkBox,
    button: Button,
    dot: GtkBox,
    icon: AppIconWidget,
}

fn create_app_slot(
    resolved: &ResolvedApp,
    config: &Config,
    icon_size: i32,
    state: &Rc<RefCell<DockState>>,
    auto_hide: &Rc<AutoHideController>,
) -> CreatedSlot {
    let container = GtkBox::new(Orientation::Vertical, 0);
    container.add_css_class("idock-app-slot");
    container.set_halign(Align::Center);
    container.set_valign(Align::End);

    let icon = load_app_icon_for_theme(resolved, icon_size, config.icon_theme.as_deref());
    let icon_clip = GtkBox::new(Orientation::Horizontal, 0);
    icon_clip.add_css_class("idock-app-icon-clip");
    icon_clip.set_overflow(Overflow::Hidden);
    icon_clip.set_halign(Align::Center);
    icon_clip.set_valign(Align::Center);
    icon_clip.set_hexpand(true);
    icon_clip.set_vexpand(true);
    icon.widget().set_halign(Align::Center);
    icon.widget().set_valign(Align::Center);
    icon_clip.append(icon.widget());

    let icon_orb = GtkBox::new(Orientation::Horizontal, 0);
    icon_orb.add_css_class("idock-app-icon");
    icon_orb.set_halign(Align::Center);
    icon_orb.set_valign(Align::Center);
    icon_orb.append(&icon_clip);

    let button = Button::new();
    button.add_css_class("idock-app-btn");
    button.add_css_class("circular");
    button.set_halign(Align::Center);
    button.set_valign(Align::Center);
    button.set_focusable(false);
    button.set_child(Some(&icon_orb));
    set_tooltip_enabled(
        &button,
        Some(&resolved.name),
        config.show_tooltips && !config.touch_mode,
    );

    let dot = GtkBox::new(Orientation::Horizontal, 0);
    dot.add_css_class("idock-dot");
    dot.set_halign(Align::Center);
    dot.set_visible(config.show_running_dots);

    container.append(&button);
    container.append(&dot);

    let suppress_next_click = Rc::new(Cell::new(false));

    // Left-click / tap: cycle/focus matching running windows, or launch if none are running.
    let app_click = resolved.clone();
    let state_click = Rc::clone(state);
    let hide_click = Rc::clone(auto_hide);
    let suppress_click = Rc::clone(&suppress_next_click);
    button.connect_clicked(move |_| {
        if suppress_click.replace(false) {
            return;
        }
        let launched = {
            let st = state_click.borrow();
            let matching: Vec<u64> = st
                .tracker
                .windows_matching(|id| app_click.matches_app_id(id))
                .into_iter()
                .map(|w| w.id)
                .collect();
            if let Some(target_id) = st.tracker.next_window_to_focus(&matching) {
                actions::focus_window(target_id);
                false
            } else {
                actions::launch_app(
                    &app_click.command,
                    app_click.terminal,
                    st.config.terminal.as_deref(),
                );
                true
            }
        };
        if launched {
            start_launch_bounce(&state_click, &app_click);
        }
        hide_click.note_interaction_after_tap();
    });

    // Right-click: native popover menu (Focus / New Window / Close).
    let right_click = GestureClick::builder().button(3).build();
    let app_menu = resolved.clone();
    let state_menu = Rc::clone(state);
    let hide_menu = Rc::clone(auto_hide);
    let btn_weak = button.downgrade();
    right_click.connect_pressed(move |_, _, _, _| {
        let Some(anchor) = btn_weak.upgrade() else {
            return;
        };
        show_app_popover(&anchor, &app_menu, &state_menu, &hide_menu);
    });
    button.add_controller(right_click);

    // Touch long-press: open the same context menu without triggering click/launch.
    if config.touch_mode {
        let long_press = GestureLongPress::builder()
            .delay_factor((f64::from(config.long_press_ms) / 500.0).clamp(0.4, 4.0))
            .build();
        let app_lp = resolved.clone();
        let state_lp = Rc::clone(state);
        let hide_lp = Rc::clone(auto_hide);
        let btn_weak_lp = button.downgrade();
        let suppress_lp = Rc::clone(&suppress_next_click);
        long_press.connect_pressed(move |gesture, _, _| {
            let Some(anchor) = btn_weak_lp.upgrade() else {
                return;
            };
            suppress_lp.set(true);
            gesture.set_state(gtk4::EventSequenceState::Claimed);
            show_app_popover(&anchor, &app_lp, &state_lp, &hide_lp);
        });
        button.add_controller(long_press);
    }

    CreatedSlot {
        container,
        button,
        dot,
        icon,
    }
}

fn show_app_popover(
    anchor: &Button,
    app: &ResolvedApp,
    state: &Rc<RefCell<DockState>>,
    auto_hide: &Rc<AutoHideController>,
) {
    let scope_class = state.borrow().scope_class.clone();
    let popover = Popover::new();
    popover.add_css_class("idock-popover");
    popover.add_css_class(&scope_class);
    popover.set_has_arrow(true);
    popover.set_position(PositionType::Top);
    popover.set_parent(anchor);
    popover.set_autohide(true);

    auto_hide.popover_opened();

    let menu_box = GtkBox::new(Orientation::Vertical, 2);
    let title = Label::new(Some(&app.name));
    title.set_halign(Align::Start);
    title.set_margin_start(12);
    title.set_margin_end(12);
    title.set_margin_top(6);
    title.set_margin_bottom(4);
    title.add_css_class("heading");
    menu_box.append(&title);

    let (matching_ids, is_running, term_pref) = {
        let st = state.borrow();
        let ids: Vec<u64> = st
            .tracker
            .windows_matching(|id| app.matches_app_id(id))
            .into_iter()
            .map(|w| w.id)
            .collect();
        let running = !ids.is_empty();
        (ids, running, st.config.terminal.clone())
    };

    if is_running {
        let focus_label = if matching_ids.len() > 1 {
            format!("Switch Windows ({})", matching_ids.len())
        } else {
            "Focus Window".to_string()
        };
        let focus_btn = make_menu_button(&focus_label, false);
        let popover_ref = popover.clone();
        let state_ref = Rc::clone(state);
        let ids = matching_ids.clone();
        focus_btn.connect_clicked(move |_| {
            let st = state_ref.borrow();
            if let Some(id) = st.tracker.next_window_to_focus(&ids) {
                actions::focus_window(id);
            }
            popover_ref.popdown();
        });
        menu_box.append(&focus_btn);
    }

    let launch_label = if is_running { "New Window" } else { "Open" };
    let launch_btn = make_menu_button(launch_label, false);
    let cmd = app.command.clone();
    let is_term = app.terminal;
    let app_launch = app.clone();
    let state_launch = Rc::clone(state);
    let popover_ref = popover.clone();
    launch_btn.connect_clicked(move |_| {
        actions::launch_app(&cmd, is_term, term_pref.as_deref());
        if !is_running {
            start_launch_bounce(&state_launch, &app_launch);
        }
        popover_ref.popdown();
    });
    menu_box.append(&launch_btn);

    if is_running {
        let close_label = if matching_ids.len() > 1 {
            format!("Close All ({})", matching_ids.len())
        } else {
            "Close Window".to_string()
        };
        let close_btn = make_menu_button(&close_label, true);
        let popover_ref = popover.clone();
        close_btn.connect_clicked(move |_| {
            for id in &matching_ids {
                actions::close_window(*id);
            }
            popover_ref.popdown();
        });
        menu_box.append(&close_btn);
    }

    popover.set_child(Some(&menu_box));
    let hide_closed = Rc::clone(auto_hide);
    popover.connect_closed(move |p| {
        p.unparent();
        hide_closed.popover_closed();
    });
    popover.popup();
}

fn make_menu_button(label_text: &str, destructive: bool) -> Button {
    let label = Label::new(Some(label_text));
    label.set_halign(Align::Start);
    let btn = Button::new();
    btn.set_child(Some(&label));
    btn.add_css_class("idock-menu-item");
    if destructive {
        btn.add_css_class("destructive");
    }
    btn
}

fn refresh_ui(
    state: &Rc<RefCell<DockState>>,
    widgets: &Rc<DockWidgets>,
    auto_hide: &Rc<AutoHideController>,
) {
    let (
        pinned_updates,
        focused_title,
        ipc_connected,
        has_windows,
        show_tooltips,
        back_action,
        back_hold_action,
        close_action,
        close_hold_action,
        unpinned_rebuild,
    ) = {
        let mut st = state.borrow_mut();

        let pinned_updates: Vec<(bool, bool, bool, usize)> = st
            .pinned_apps
            .iter()
            .map(|app| {
                let wins = st.tracker.windows_matching(|id| app.matches_app_id(id));
                let running = !wins.is_empty();
                let focused = wins.iter().any(|w| w.is_focused);
                let urgent = wins.iter().any(|w| w.is_urgent);
                (running, focused, urgent, wins.len())
            })
            .collect();

        let unpinned_rebuild = if st.config.show_unpinned_running {
            let mut seen = HashSet::new();
            let mut app_ids = Vec::new();
            for win in st.tracker.all_windows() {
                let Some(ref aid) = win.app_id else {
                    continue;
                };
                if st.pinned_apps.iter().any(|p| p.matches_app_id(aid)) {
                    continue;
                }
                let key = aid.to_ascii_lowercase();
                if seen.insert(key) {
                    app_ids.push(aid.clone());
                }
            }
            if app_ids != st.unpinned_signature {
                st.unpinned_signature = app_ids.clone();
                let resolved: Vec<ResolvedApp> = app_ids
                    .iter()
                    .map(|aid| desktop::resolve_running_app(aid, &st.desktop_entries))
                    .collect();
                Some(resolved)
            } else {
                None
            }
        } else {
            None
        };

        let focused_title = st.tracker.focused_window().map(window_display_name);
        (
            pinned_updates,
            focused_title,
            st.ipc_connected,
            st.tracker.has_windows(),
            st.config.show_tooltips && !st.config.touch_mode,
            st.config.back_action,
            st.config.back_hold_action,
            st.config.close_action,
            st.config.close_hold_action,
            unpinned_rebuild,
        )
    };

    auto_hide.set_window_presence(ipc_connected, has_windows);
    sync_launch_classes(state);

    // Update pinned indicators
    for (slot, (running, focused, urgent, count)) in widgets
        .pinned_slots
        .borrow()
        .iter()
        .zip(pinned_updates.iter())
    {
        apply_slot_state(slot, *running, *focused, *urgent, *count, show_tooltips);
    }

    // Rebuild unpinned running section if changed
    if let Some(new_apps) = unpinned_rebuild {
        while let Some(child) = widgets.unpinned_box.first_child() {
            widgets.unpinned_box.remove(&child);
        }
        let cfg = state.borrow().config.clone();
        let current_icon_size = widgets.last_layout.borrow().icon_size;
        let visible = {
            let mut slots = widgets.unpinned_slots.borrow_mut();
            slots.clear();
            for app in new_apps {
                let created = create_app_slot(&app, &cfg, current_icon_size, state, auto_hide);
                widgets.unpinned_box.append(&created.container);
                slots.push(AppSlotWidgets {
                    app,
                    button: created.button,
                    dot: created.dot,
                    icon: created.icon,
                });
            }
            !slots.is_empty()
        };
        widgets.unpinned_sep.set_visible(visible);
        widgets.unpinned_box.set_visible(visible);
        apply_responsive_layout(state, widgets);
    }

    // Update unpinned indicators
    {
        let st = state.borrow();
        for slot in widgets.unpinned_slots.borrow().iter() {
            let wins = st
                .tracker
                .windows_matching(|id| slot.app.matches_app_id(id));
            apply_slot_state(
                slot,
                !wins.is_empty(),
                wins.iter().any(|w| w.is_focused),
                wins.iter().any(|w| w.is_urgent),
                wins.len(),
                show_tooltips,
            );
        }
    }

    if let Some(ref btn) = widgets.back_button {
        update_action_button_state(
            btn,
            back_action,
            back_hold_action,
            ipc_connected,
            focused_title.as_deref(),
            show_tooltips,
        );
    }

    if let Some(ref btn) = widgets.close_button {
        update_action_button_state(
            btn,
            close_action,
            close_hold_action,
            ipc_connected,
            focused_title.as_deref(),
            show_tooltips,
        );
    }
}

fn set_tooltip_enabled(widget: &impl WidgetExt, text: Option<&str>, enabled: bool) {
    if !enabled {
        widget.set_has_tooltip(false);
        return;
    }
    if widget.tooltip_text().as_deref() != text {
        widget.set_tooltip_text(text);
    }
}

#[derive(Clone, Copy)]
enum ButtonSlot {
    Back,
    Close,
}

impl ButtonSlot {
    fn actions(self, config: &Config) -> (ButtonAction, ButtonAction) {
        match self {
            ButtonSlot::Back => (config.back_action, config.back_hold_action),
            ButtonSlot::Close => (config.close_action, config.close_hold_action),
        }
    }

    fn command(self, config: &Config, hold: bool) -> &[String] {
        match (self, hold) {
            (ButtonSlot::Back, false) => &config.back_command,
            (ButtonSlot::Back, true) => &config.back_hold_command,
            (ButtonSlot::Close, false) => &config.close_command,
            (ButtonSlot::Close, true) => &config.close_hold_command,
        }
    }
}

fn wire_action_button(
    btn: &Button,
    slot: ButtonSlot,
    config: &Config,
    app: &Application,
    app_drawer: &AppDrawer,
    state: &Rc<RefCell<DockState>>,
    auto_hide: &Rc<AutoHideController>,
) {
    let (tap_action, hold_action) = slot.actions(config);
    let tip = button_tooltip(tap_action, hold_action, false, None);
    set_tooltip_enabled(btn, Some(&tip), config.show_tooltips && !config.touch_mode);

    let suppress_click = Rc::new(Cell::new(false));
    let suppress_tap = Rc::clone(&suppress_click);
    let state_tap = Rc::clone(state);
    let hide_tap = Rc::clone(auto_hide);
    let app_tap = app.clone();
    let drawer_tap = app_drawer.clone();
    btn.connect_clicked(move |_| {
        if suppress_tap.replace(false) {
            return;
        }
        let ran = run_slot_action(slot, false, &app_tap, &drawer_tap, &state_tap, &hide_tap);
        if ran != ButtonAction::AppDrawer && ran != ButtonAction::None {
            hide_tap.note_interaction_after_tap();
        }
    });

    if hold_action != ButtonAction::None {
        let hold_gesture = GestureLongPress::builder()
            .delay_factor((f64::from(config.long_press_ms.max(650)) / 500.0).clamp(0.8, 4.0))
            .build();
        let suppress_lp = Rc::clone(&suppress_click);
        let state_lp = Rc::clone(state);
        let hide_lp = Rc::clone(auto_hide);
        let app_lp = app.clone();
        let drawer_lp = app_drawer.clone();
        hold_gesture.connect_pressed(move |gesture, _, _| {
            suppress_lp.set(true);
            gesture.set_state(gtk4::EventSequenceState::Claimed);
            run_slot_action(slot, true, &app_lp, &drawer_lp, &state_lp, &hide_lp);
        });
        btn.add_controller(hold_gesture);
    }
}

fn run_slot_action(
    slot: ButtonSlot,
    hold: bool,
    app: &Application,
    app_drawer: &AppDrawer,
    state: &Rc<RefCell<DockState>>,
    auto_hide: &Rc<AutoHideController>,
) -> ButtonAction {
    let action = {
        let st = state.borrow();
        let (tap_action, hold_action) = slot.actions(&st.config);
        let selected = if hold { hold_action } else { tap_action };
        if selected != ButtonAction::AppDrawer && selected != ButtonAction::None {
            let cmd = slot.command(&st.config, hold);
            actions::execute_button_action(selected, cmd, &st.config, &st.tracker);
        }
        selected
    };
    if action == ButtonAction::AppDrawer {
        let (cfg, target_mon, avail, scope) = {
            let st = state.borrow();
            (
                st.config.clone(),
                st.target_monitor.clone(),
                resolve_available_width(&st.config, st.target_monitor.as_ref()),
                st.scope_class.clone(),
            )
        };
        let hide_open = Rc::clone(auto_hide);
        let hide_close = Rc::clone(auto_hide);
        let state_launch = Rc::clone(state);
        app_drawer.toggle(
            app,
            &cfg,
            target_mon.as_ref(),
            avail,
            &scope,
            move || hide_open.popover_opened(),
            move || hide_close.popover_closed(),
            move |launched| start_launch_bounce_if_pinned(&state_launch, launched),
        );
    }
    action
}

fn update_action_button_state(
    btn: &Button,
    tap: ButtonAction,
    hold: ButtonAction,
    ipc_connected: bool,
    focused_title: Option<&str>,
    show_tooltips: bool,
) {
    btn.set_sensitive(button_is_sensitive(tap, hold, ipc_connected));
    if tap == ButtonAction::CloseWindow && focused_title.is_none() {
        btn.add_css_class("no-window");
    } else {
        btn.remove_css_class("no-window");
    }
    if show_tooltips {
        let tip = button_tooltip(tap, hold, ipc_connected, focused_title);
        set_tooltip_enabled(btn, Some(&tip), true);
    } else {
        set_tooltip_enabled(btn, None, false);
    }
}

fn button_is_sensitive(tap: ButtonAction, hold: ButtonAction, ipc_connected: bool) -> bool {
    let tap_ready = tap != ButtonAction::None && (ipc_connected || !tap.needs_ipc());
    let hold_ready = hold != ButtonAction::None && (ipc_connected || !hold.needs_ipc());
    tap_ready || hold_ready
}

fn button_tooltip(
    tap: ButtonAction,
    hold: ButtonAction,
    ipc_connected: bool,
    focused_title: Option<&str>,
) -> String {
    let base = match (tap, ipc_connected, focused_title) {
        (ButtonAction::CloseWindow, false, _) => {
            if hold != ButtonAction::None && !hold.needs_ipc() {
                return format!(
                    "Hold: {} (waiting for niri IPC to close windows)",
                    hold.short_label()
                );
            }
            "Close Active Window (waiting for niri IPC)".to_string()
        }
        (ButtonAction::CloseWindow, true, Some(name)) => format!("Close {name}"),
        (ButtonAction::CloseWindow, true, None) => "No active window".to_string(),
        _ => tap.label().to_string(),
    };

    if hold == ButtonAction::None {
        base
    } else {
        format!("{base} (hold: {})", hold.short_label())
    }
}

fn apply_slot_state(
    slot: &AppSlotWidgets,
    running: bool,
    focused: bool,
    urgent: bool,
    count: usize,
    show_tooltips: bool,
) {
    slot.dot.remove_css_class("running");
    slot.dot.remove_css_class("focused");
    slot.dot.remove_css_class("urgent");
    slot.button.remove_css_class("focused");

    if urgent {
        slot.dot.add_css_class("urgent");
    } else if focused {
        slot.dot.add_css_class("focused");
        slot.button.add_css_class("focused");
    } else if running {
        slot.dot.add_css_class("running");
    }

    if show_tooltips {
        let tip = if count > 1 {
            format!("{} ({count} windows)", slot.app.name)
        } else {
            slot.app.name.clone()
        };
        set_tooltip_enabled(&slot.button, Some(&tip), true);
    } else {
        set_tooltip_enabled(&slot.button, None, false);
    }
}

fn window_display_name(win: &NiriWindow) -> String {
    if let Some(ref title) = win.title {
        let trimmed = title.trim();
        if !trimmed.is_empty() {
            let short = if trimmed.chars().count() > 42 {
                let mut s: String = trimmed.chars().take(41).collect();
                s.push('…');
                s
            } else {
                trimmed.to_string()
            };
            return format!("\"{short}\"");
        }
    }
    if let Some(ref app_id) = win.app_id {
        if !app_id.trim().is_empty() {
            return format!("\"{}\"", app_id.trim());
        }
    }
    "active window".to_string()
}

fn create_separator() -> GtkBox {
    let sep = GtkBox::new(Orientation::Vertical, 0);
    sep.add_css_class("idock-separator");
    sep.set_valign(Align::Fill);
    sep
}

fn apply_icon_theme(config: &Config) {
    let extra_paths = extra_icon_search_paths();
    let mut all_paths = extra_paths.clone();

    if let Some(display) = gdk::Display::default() {
        let theme = gtk4::IconTheme::for_display(&display);
        let existing = theme.search_path();
        for dir in &extra_paths {
            if dir.is_dir() && !existing.iter().any(|p| p == dir) {
                theme.add_search_path(dir);
            }
        }
        all_paths = theme.search_path();
    }

    let Some(settings) = Settings::default() else {
        return;
    };

    if let Some(requested) = config
        .icon_theme
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if !all_paths
            .iter()
            .any(|dir| dir.join(requested).join("index.theme").is_file())
        {
            eprintln!(
                "idock: warning: icon theme '{requested}' not found in GTK icon search paths"
            );
        }
        settings.set_gtk_icon_theme_name(Some(requested));
        return;
    }

    let current = settings.gtk_icon_theme_name();
    let current_is_default = current
        .as_deref()
        .map(is_default_icon_theme)
        .unwrap_or(true);
    if !current_is_default {
        return;
    }

    if let Some(detected) = detect_icon_theme() {
        settings.set_gtk_icon_theme_name(Some(&detected));
    }
}

fn extra_icon_search_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Ok(xdg_data_home) = std::env::var("XDG_DATA_HOME") {
        if !xdg_data_home.trim().is_empty() {
            paths.push(PathBuf::from(xdg_data_home).join("icons"));
        }
    } else if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            let home_path = PathBuf::from(home);
            paths.push(home_path.join(".local/share/icons"));
            paths.push(home_path.join(".icons"));
            paths.push(home_path.join(".local/share/flatpak/exports/share/icons"));
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            let legacy = PathBuf::from(home).join(".icons");
            if !paths.iter().any(|p| p == &legacy) {
                paths.push(legacy);
            }
        }
    }
    if let Ok(xdg_data_dirs) = std::env::var("XDG_DATA_DIRS") {
        for base in xdg_data_dirs.split(':').filter(|p| !p.trim().is_empty()) {
            paths.push(PathBuf::from(base).join("icons"));
        }
    } else {
        paths.push(PathBuf::from("/usr/local/share/icons"));
        paths.push(PathBuf::from("/usr/share/icons"));
    }
    paths.push(PathBuf::from("/var/lib/flatpak/exports/share/icons"));
    paths.push(PathBuf::from("/usr/share/pixmaps"));
    paths
}

fn is_default_icon_theme(name: &str) -> bool {
    let trimmed = name.trim();
    trimmed.is_empty() || trimmed == "Adwaita" || trimmed == "hicolor"
}

fn detect_icon_theme() -> Option<String> {
    let config_root = std::env::var("XDG_CONFIG_HOME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var("HOME")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .map(|h| PathBuf::from(h).join(".config"))
        });

    if let Some(root) = config_root {
        // Explicit GTK4 config always wins, even if it chooses Adwaita.
        if let Ok(contents) = std::fs::read_to_string(root.join("gtk-4.0/settings.ini")) {
            if let Some(theme) = parse_ini_value(&contents, "Settings", "gtk-icon-theme-name") {
                return (!theme.is_empty()).then_some(theme);
            }
        }

        // Fall back to GTK3 or KDE settings when GTK4 has no explicit icon theme (common on niri).
        if let Ok(contents) = std::fs::read_to_string(root.join("gtk-3.0/settings.ini")) {
            if let Some(theme) = parse_ini_value(&contents, "Settings", "gtk-icon-theme-name") {
                if !is_default_icon_theme(&theme) {
                    return Some(theme);
                }
            }
        }
        if let Ok(contents) = std::fs::read_to_string(root.join("kdeglobals")) {
            if let Some(theme) = parse_ini_value(&contents, "Icons", "Theme") {
                if !is_default_icon_theme(&theme) {
                    return Some(theme);
                }
            }
        }
    }

    let output = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    let cleaned = raw.trim().trim_matches('\'').trim_matches('"').trim();
    (!is_default_icon_theme(cleaned)).then(|| cleaned.to_string())
}

fn parse_ini_value(content: &str, section: &str, key: &str) -> Option<String> {
    let mut in_section = false;
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            in_section = line[1..line.len() - 1].trim() == section;
            continue;
        }
        if !in_section {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        if k.trim() == key {
            let cleaned = v.trim().trim_matches('"').trim_matches('\'').trim();
            return (!cleaned.is_empty()).then(|| cleaned.to_string());
        }
    }
    None
}

fn strip_icon_extension(name: &str) -> &str {
    for ext in [".png", ".svg", ".xpm", ".ico"] {
        if name.len() > ext.len() && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext) {
            return &name[..name.len() - ext.len()];
        }
    }
    name
}

fn push_unique(out: &mut Vec<String>, candidate: &str) {
    let trimmed = candidate.trim();
    if !trimmed.is_empty() && !out.iter().any(|c| c == trimmed) {
        out.push(trimmed.to_string());
    }
}

fn push_icon_variants(out: &mut Vec<String>, raw: &str) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    let stem = strip_icon_extension(trimmed);
    push_unique(out, trimmed);
    push_unique(out, stem);
    let lower = stem.to_ascii_lowercase();
    push_unique(out, &lower);
    if let Some(tail) = stem.rsplit('.').next() {
        if tail != stem {
            push_unique(out, tail);
            push_unique(out, &tail.to_ascii_lowercase());
        }
    }
}

fn icon_lookup_candidates(app: &ResolvedApp) -> Vec<String> {
    let mut candidates = Vec::new();
    if let Some(ref icon) = app.icon {
        let path = Path::new(icon);
        if path.is_absolute() {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                push_icon_variants(&mut candidates, stem);
            }
        } else {
            push_icon_variants(&mut candidates, icon);
        }
    }
    if let Some(ref desktop_id) = app.desktop_id {
        push_icon_variants(&mut candidates, desktop_id);
    }
    for aid in &app.match_app_ids {
        push_icon_variants(&mut candidates, aid);
    }
    candidates
}

pub(crate) fn load_app_icon_for_theme(
    app: &ResolvedApp,
    icon_size: i32,
    theme_override: Option<&str>,
) -> AppIconWidget {
    // Check the active (or monitor-specific) GTK icon theme first so icon packs can override absolute .desktop paths.
    if let Some(display) = gdk::Display::default() {
        let display_theme = gtk4::IconTheme::for_display(&display);
        let current_name = Settings::default().and_then(|s| s.gtk_icon_theme_name());
        let custom_name = theme_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .filter(|name| current_name.as_deref() != Some(*name));

        let candidates = icon_lookup_candidates(app);
        if let Some(name) = custom_name {
            let custom = gtk4::IconTheme::new();
            let paths = display_theme.search_path();
            custom.set_search_path(&paths.iter().map(PathBuf::as_path).collect::<Vec<_>>());
            custom.set_theme_name(Some(name));
            for candidate in &candidates {
                if custom.has_icon(candidate) {
                    let paintable = custom.lookup_icon(
                        candidate,
                        &[],
                        icon_size,
                        1,
                        gtk4::TextDirection::None,
                        gtk4::IconLookupFlags::empty(),
                    );
                    let img = Image::from_paintable(Some(&paintable));
                    img.set_pixel_size(icon_size);
                    return AppIconWidget::Image(img);
                }
            }
        } else {
            for candidate in &candidates {
                if display_theme.has_icon(candidate) {
                    let img = Image::from_icon_name(candidate);
                    img.set_pixel_size(icon_size);
                    return AppIconWidget::Image(img);
                }
            }
        }
    }

    if let Some(ref icon_spec) = app.icon {
        let path = Path::new(icon_spec);
        if path.is_absolute() && path.is_file() {
            let img = Image::from_file(path);
            img.set_pixel_size(icon_size);
            return AppIconWidget::Image(img);
        }
    }

    AppIconWidget::Vector(create_vector_icon(icon_size, draw_fallback_app_icon))
}

pub(crate) fn create_vector_icon<F>(size: i32, draw_fn: F) -> DrawingArea
where
    F: Fn(&DrawingArea, &gtk4::cairo::Context, i32, i32) + 'static,
{
    let area = DrawingArea::new();
    area.set_content_width(size);
    area.set_content_height(size);
    area.set_halign(Align::Center);
    area.set_valign(Align::Center);
    area.set_draw_func(draw_fn);
    area
}

fn draw_back_icon(area: &DrawingArea, cr: &gtk4::cairo::Context, width: i32, height: i32) {
    let fg = area.color();
    let w = width as f64;
    let h = height as f64;
    let stroke = (w.min(h) * 0.12).clamp(1.8, 3.0);

    cr.set_source_rgba(
        fg.red() as f64,
        fg.green() as f64,
        fg.blue() as f64,
        fg.alpha() as f64,
    );
    cr.set_line_width(stroke);
    cr.set_line_cap(gtk4::cairo::LineCap::Round);
    cr.set_line_join(gtk4::cairo::LineJoin::Round);

    cr.move_to(w * 0.62, h * 0.24);
    cr.line_to(w * 0.34, h * 0.50);
    cr.line_to(w * 0.62, h * 0.76);
    let _ = cr.stroke();
}

fn draw_drawer_icon(area: &DrawingArea, cr: &gtk4::cairo::Context, width: i32, height: i32) {
    let fg = area.color();
    let w = width as f64;
    let h = height as f64;
    let side = w.min(h);
    let cell = side * 0.17;
    let gap = side * 0.105;
    let grid = cell * 3.0 + gap * 2.0;
    let start_x = (w - grid) / 2.0;
    let start_y = (h - grid) / 2.0;
    let radius = cell * 0.28;

    cr.set_source_rgba(
        fg.red() as f64,
        fg.green() as f64,
        fg.blue() as f64,
        fg.alpha() as f64,
    );
    for row in 0..3 {
        for col in 0..3 {
            let x = start_x + col as f64 * (cell + gap);
            let y = start_y + row as f64 * (cell + gap);
            rounded_rect(cr, x, y, cell, cell, radius);
            let _ = cr.fill();
        }
    }
}

pub(crate) fn draw_close_icon(
    area: &DrawingArea,
    cr: &gtk4::cairo::Context,
    width: i32,
    height: i32,
) {
    let fg = area.color();
    let w = width as f64;
    let h = height as f64;
    let stroke = (w.min(h) * 0.12).clamp(1.8, 3.0);

    cr.set_source_rgba(
        fg.red() as f64,
        fg.green() as f64,
        fg.blue() as f64,
        fg.alpha() as f64,
    );
    cr.set_line_width(stroke);
    cr.set_line_cap(gtk4::cairo::LineCap::Round);

    cr.move_to(w * 0.28, h * 0.28);
    cr.line_to(w * 0.72, h * 0.72);
    cr.move_to(w * 0.72, h * 0.28);
    cr.line_to(w * 0.28, h * 0.72);
    let _ = cr.stroke();
}

fn draw_tray_icon(area: &DrawingArea, cr: &gtk4::cairo::Context, width: i32, height: i32) {
    let fg = area.color();
    let w = width as f64;
    let h = height as f64;
    let stroke = (w.min(h) * 0.095).clamp(1.5, 2.4);

    cr.set_source_rgba(
        fg.red() as f64,
        fg.green() as f64,
        fg.blue() as f64,
        fg.alpha() as f64,
    );
    cr.set_line_width(stroke);
    cr.set_line_cap(gtk4::cairo::LineCap::Round);
    cr.set_line_join(gtk4::cairo::LineJoin::Round);

    // Top diamond (front card of macOS stack)
    cr.move_to(w * 0.50, h * 0.20);
    cr.line_to(w * 0.80, h * 0.36);
    cr.line_to(w * 0.50, h * 0.52);
    cr.line_to(w * 0.20, h * 0.36);
    cr.close_path();
    let _ = cr.stroke();

    // Middle stacked layer chevron
    cr.move_to(w * 0.20, h * 0.52);
    cr.line_to(w * 0.50, h * 0.68);
    cr.line_to(w * 0.80, h * 0.52);
    let _ = cr.stroke();

    // Bottom stacked layer chevron
    cr.move_to(w * 0.20, h * 0.68);
    cr.line_to(w * 0.50, h * 0.84);
    cr.line_to(w * 0.80, h * 0.68);
    let _ = cr.stroke();
}

fn draw_fallback_app_icon(_area: &DrawingArea, cr: &gtk4::cairo::Context, width: i32, height: i32) {
    let w = width as f64;
    let h = height as f64;
    let side = w.min(h);
    let cx = w / 2.0;
    let cy = h / 2.0;
    let bg_r = side * 0.44;

    cr.arc(cx, cy, bg_r, 0.0, 2.0 * PI);
    cr.set_source_rgba(0.39, 0.45, 0.55, 0.42);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(0.90, 0.93, 0.98, 0.46);
    cr.set_line_width(1.2);
    let _ = cr.stroke();

    // Single minimal emblem so missing app icons cannot be mistaken for the App Drawer grid.
    let outer_r = side * 0.22;
    cr.arc(cx, cy, outer_r, 0.0, 2.0 * PI);
    cr.set_source_rgba(0.96, 0.97, 1.0, 0.28);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(0.96, 0.97, 1.0, 0.88);
    cr.set_line_width((side * 0.048).clamp(1.2, 2.2));
    let _ = cr.stroke();
}

fn rounded_rect(cr: &gtk4::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * PI / 2.0);
    cr.close_path();
}

fn install_css(config: &Config, layout: &EffectiveLayout, scope_class: &str) -> CssProvider {
    let prefer_dark = Settings::default()
        .map(|s| s.is_gtk_application_prefer_dark_theme())
        .unwrap_or(true);
    let is_dark = style::resolve_is_dark(config, prefer_dark);

    let provider = CssProvider::new();
    provider.load_from_string(&style::generate_css(config, is_dark, layout, scope_class));

    if let Some(display) = gdk::Display::default() {
        // Outrank desktop ~/.config/gtk-4.0/gtk.css (PRIORITY_USER) so global button/window
        // rules cannot turn dock corners black or override circular buttons and hover styles.
        // Explicit `idock --css` overrides load higher at STYLE_PROVIDER_PRIORITY_USER + 2.
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_USER + 1,
        );
    }

    provider
}

fn find_monitor(spec: &str) -> Option<gdk::Monitor> {
    let display = gdk::Display::default()?;
    let monitors = display.monitors();
    let spec_lower = spec.to_ascii_lowercase();

    // First pass: exact connector name match (case-insensitive, e.g. "eDP-1", "HDMI-A-1").
    for idx in 0..monitors.n_items() {
        if let Some(obj) = monitors.item(idx) {
            if let Ok(monitor) = obj.downcast::<gdk::Monitor>() {
                if monitor
                    .connector()
                    .map(|c| c.eq_ignore_ascii_case(spec))
                    .unwrap_or(false)
                {
                    return Some(monitor);
                }
            }
        }
    }

    // Second pass: model/description substring match.
    for idx in 0..monitors.n_items() {
        if let Some(obj) = monitors.item(idx) {
            if let Ok(monitor) = obj.downcast::<gdk::Monitor>() {
                let model_hit = monitor
                    .model()
                    .map(|m| m.to_ascii_lowercase().contains(&spec_lower))
                    .unwrap_or(false);
                let desc_hit = monitor
                    .description()
                    .map(|d| d.to_ascii_lowercase().contains(&spec_lower))
                    .unwrap_or(false);
                if model_hit || desc_hit {
                    return Some(monitor);
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_policy() -> AutoHidePolicy {
        let cfg = Config {
            auto_hide: true,
            auto_hide_delay_ms: 650,
            auto_hide_keep_visible_when_empty: true,
            ..Default::default()
        };
        let mut p = AutoHidePolicy::new(&cfg);
        p.startup_hold = false;
        p.ipc_connected = true;
        p.has_windows = true;
        p
    }

    #[test]
    fn active_touch_prevents_hiding_even_past_hold_deadline() {
        let mut p = test_policy();
        p.on_touch_begin(1_000);
        assert!(p.should_stay_visible());
        assert_eq!(p.next_hide_delay_ms(10_000, 650), None);

        let delay = p.on_touch_end(10_000);
        assert_eq!(delay, Some(TOUCH_AFTER_INTERACTION_MS));
    }

    #[test]
    fn unrelated_ipc_events_do_not_shorten_touch_hold() {
        let mut p = test_policy();
        assert_eq!(
            p.on_interaction_pulse(1_000, TOUCH_REVEAL_HOLD_MS),
            Some(TOUCH_REVEAL_HOLD_MS)
        );
        // Same ipc_connected/has_windows (e.g. window title or focus changed)
        assert_eq!(
            p.on_window_presence_change(1_200, true, true),
            WindowPresenceAction::NoChange
        );
        // Even if has_windows flips true -> true or false -> true, remaining hold is respected.
        p.has_windows = false;
        assert_eq!(
            p.on_window_presence_change(1_200, true, true),
            WindowPresenceAction::ScheduleHide(TOUCH_REVEAL_HOLD_MS - 200)
        );
    }

    #[test]
    fn scroll_and_tap_extend_hold_without_hiding_early() {
        let mut p = test_policy();
        assert_eq!(
            p.on_interaction_pulse(1_000, TOUCH_AFTER_INTERACTION_MS),
            Some(TOUCH_AFTER_INTERACTION_MS)
        );
        assert_eq!(
            p.on_interaction_pulse(2_500, TOUCH_AFTER_INTERACTION_MS),
            Some(TOUCH_AFTER_INTERACTION_MS)
        );
        assert_eq!(p.remaining_hold_ms(3_000), 1_700);
        assert_eq!(p.next_hide_delay_ms(3_000, 650), Some(1_700));
    }

    #[test]
    fn popover_clears_stuck_press_and_resumes_auto_hide_on_close() {
        let mut p = test_policy();
        p.on_touch_begin(1_000);
        p.on_popover_opened();
        assert_eq!(p.active_touches, 0);
        assert_eq!(p.active_popovers, 1);
        assert!(p.should_stay_visible());

        let delay = p.on_popover_closed(2_000);
        assert_eq!(p.active_popovers, 0);
        assert_eq!(delay, Some(TOUCH_AFTER_INTERACTION_MS - 1_000));
    }

    #[test]
    fn explicit_swipe_down_overrides_hold_and_ignores_trailing_release() {
        let mut p = test_policy();
        p.on_touch_begin(1_000);
        assert!(p.on_explicit_hide());
        assert_eq!(p.active_touches, 0);
        assert_eq!(p.hold_until_ms, 0);
        assert_eq!(p.on_touch_end(1_100), None);
        assert!(!p.should_stay_visible());

        // Subsequent touch clears suppression and works normally.
        p.on_touch_begin(2_000);
        assert!(p.should_stay_visible());
        assert_eq!(p.on_touch_end(2_100), Some(TOUCH_AFTER_INTERACTION_MS));
    }

    #[test]
    fn mouse_hover_and_leave_keep_snappy_delay() {
        let mut p = test_policy();
        p.on_pointer_enter();
        p.on_button_press();
        assert_eq!(p.on_button_release(1_000), None);
        assert!(p.should_stay_visible());
        assert_eq!(p.on_pointer_leave(1_500), Some(650));
    }

    #[test]
    fn parses_icon_theme_from_gtk_and_kde_ini() {
        let gtk_ini = "\
# comment
[Settings]
gtk-theme-name=Adwaita-dark
gtk-icon-theme-name = \"Papirus-Dark\"
";
        assert_eq!(
            parse_ini_value(gtk_ini, "Settings", "gtk-icon-theme-name").as_deref(),
            Some("Papirus-Dark")
        );

        let kde_ini = "\
[General]
ColorScheme=BreezeDark

[Icons]
Theme=Tela-circle-dark
";
        assert_eq!(
            parse_ini_value(kde_ini, "Icons", "Theme").as_deref(),
            Some("Tela-circle-dark")
        );
        assert_eq!(parse_ini_value(kde_ini, "Settings", "Theme"), None);
        assert!(is_default_icon_theme("Adwaita"));
        assert!(is_default_icon_theme("hicolor"));
        assert!(is_default_icon_theme(" "));
        assert!(!is_default_icon_theme("Papirus-Dark"));
    }

    #[test]
    fn expands_icon_candidates_for_paths_extensions_and_reverse_dns() {
        let app = ResolvedApp {
            key: "test".into(),
            desktop_id: Some("org.gnome.Nautilus".into()),
            name: "Files".into(),
            icon: Some("/usr/share/pixmaps/MyApp.png".into()),
            command: vec!["nautilus".into()],
            terminal: false,
            match_app_ids: vec!["org.mozilla.firefox.svg".into()],
            pinned: true,
        };
        let cands = icon_lookup_candidates(&app);
        assert_eq!(cands[0], "MyApp");
        assert_eq!(cands[1], "myapp");
        assert!(cands.contains(&"org.gnome.Nautilus".to_string()));
        assert!(cands.contains(&"nautilus".to_string()));
        assert!(cands.contains(&"org.mozilla.firefox".to_string()));
        assert!(cands.contains(&"firefox".to_string()));
    }

    #[test]
    fn computes_button_sensitivity_and_tooltips() {
        assert!(button_is_sensitive(
            ButtonAction::CloseWindow,
            ButtonAction::Suspend,
            false
        ));
        assert!(!button_is_sensitive(
            ButtonAction::FocusPrevious,
            ButtonAction::None,
            false
        ));
        assert!(button_is_sensitive(
            ButtonAction::FocusPrevious,
            ButtonAction::QuitNiri,
            true
        ));
        assert_eq!(
            button_tooltip(
                ButtonAction::CloseWindow,
                ButtonAction::Suspend,
                true,
                Some("\"Firefox\"")
            ),
            "Close \"Firefox\" (hold: suspend)"
        );
        assert_eq!(
            button_tooltip(
                ButtonAction::CloseWindow,
                ButtonAction::Suspend,
                false,
                None
            ),
            "Hold: suspend (waiting for niri IPC to close windows)"
        );
        assert_eq!(
            button_tooltip(
                ButtonAction::FocusPrevious,
                ButtonAction::QuitNiri,
                true,
                None
            ),
            "Back (Previous Window) (hold: exit niri)"
        );
        assert_eq!(
            button_tooltip(ButtonAction::FocusPrevious, ButtonAction::None, true, None),
            "Back (Previous Window)"
        );
    }

    #[test]
    fn tracks_launch_bounce_until_window_opens_or_timeout() {
        let firefox = ResolvedApp {
            key: "firefox".into(),
            name: "Firefox".into(),
            desktop_id: Some("firefox".into()),
            icon: Some("firefox".into()),
            command: vec!["firefox".into()],
            match_app_ids: vec!["firefox".into(), "mozilla".into()],
            terminal: false,
            pinned: true,
        };
        let files = ResolvedApp {
            key: "org.gnome.nautilus".into(),
            name: "Files".into(),
            desktop_id: Some("org.gnome.Nautilus".into()),
            icon: Some("system-file-manager".into()),
            command: vec!["nautilus".into()],
            match_app_ids: vec!["org.gnome.nautilus".into(), "nautilus".into()],
            terminal: false,
            pinned: true,
        };
        let pinned = vec![firefox.clone(), files.clone()];

        let mut bounce = LaunchBounceTracker::default();
        assert_eq!(
            bounce.start(app_launch_key(&firefox), 1_000, true),
            LAUNCH_BOUNCE_TIMEOUT_MS as u64
        );
        assert_eq!(
            bounce.start(app_launch_key(&files), 1_000, false),
            LAUNCH_BOUNCE_NO_IPC_MS as u64
        );
        assert!(bounce.is_bouncing("firefox", 5_000));
        assert!(bounce.is_bouncing("org.gnome.nautilus", 3_999));
        assert!(!bounce.is_bouncing("org.gnome.nautilus", 4_000));

        // Re-launching extends the deadline.
        bounce.start(app_launch_key(&firefox), 6_000, true);
        let mut tracker = WindowTracker::default();
        bounce.prune(&pinned, &tracker, 14_000);
        assert!(bounce.is_bouncing("firefox", 14_000));
        assert!(!bounce.is_bouncing("org.gnome.nautilus", 14_000));

        // Opening a matching window clears the bounce immediately.
        tracker.apply(crate::niri::NiriEvent::WindowOpenedOrChanged(NiriWindow {
            id: 42,
            title: Some("Mozilla Firefox".into()),
            app_id: Some("firefox".into()),
            workspace_id: Some(1),
            is_focused: true,
            is_urgent: false,
        }));
        bounce.prune(&pinned, &tracker, 14_500);
        assert!(!bounce.is_bouncing("firefox", 14_500));

        // Matching a drawer entry to a pinned entry works by desktop_id, app_id, or executable.
        let drawer_ff = ResolvedApp {
            key: "firefox".into(),
            name: "Firefox Web Browser".into(),
            desktop_id: Some("firefox".into()),
            icon: Some("firefox".into()),
            command: vec!["/usr/bin/firefox".into()],
            match_app_ids: vec![],
            terminal: false,
            pinned: false,
        };
        assert!(drawer_app_matches_pinned(&drawer_ff, &firefox));
        assert!(!drawer_app_matches_pinned(&drawer_ff, &files));
    }

    #[test]
    fn computes_swipe_overview_threshold_and_trigger() {
        let mut cfg = Config::default();
        // Default 0.5 of iPhone 7 portrait (667px) -> center (~333.5px).
        let center = compute_swipe_overview_threshold(&cfg, Some(667));
        assert!((center - 333.5).abs() < 0.01);

        // Landscape uses half of 375px.
        let land = compute_swipe_overview_threshold(&cfg, Some(375));
        assert!((land - 187.5).abs() < 0.01);

        // Explicit pixel override supersedes ratio.
        cfg.swipe_up_overview_distance = Some(220);
        assert_eq!(compute_swipe_overview_threshold(&cfg, Some(1080)), 220.0);

        // Directional and single-shot guards.
        assert!(!should_trigger_swipe_overview(0.0, -219.0, 220.0, false));
        assert!(should_trigger_swipe_overview(0.0, -220.0, 220.0, false));
        assert!(should_trigger_swipe_overview(40.0, -250.0, 220.0, false));
        assert!(!should_trigger_swipe_overview(230.0, -250.0, 220.0, false));
        assert!(!should_trigger_swipe_overview(0.0, -300.0, 220.0, true));
        assert!(!should_trigger_swipe_overview(0.0, 250.0, 220.0, false));
    }
}
