use crate::actions;
use crate::config::{Config, LayerMode, ThemeMode};
use crate::desktop::{self, DesktopEntry, ResolvedApp};
use crate::niri::{self, IpcMessage, NiriWindow, WindowTracker};
use crate::style;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, DrawingArea,
    GestureClick, Image, Label, Orientation, Popover, PositionType, Settings,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;
use std::path::{Path, PathBuf};
use std::rc::Rc;

struct DockState {
    config: Config,
    desktop_entries: HashMap<String, DesktopEntry>,
    pinned_apps: Vec<ResolvedApp>,
    tracker: WindowTracker,
    ipc_connected: bool,
    unpinned_signature: Vec<String>,
}

struct AppSlotWidgets {
    app: ResolvedApp,
    button: Button,
    dot: GtkBox,
}

struct DockWidgets {
    pinned_slots: Rc<RefCell<Vec<AppSlotWidgets>>>,
    unpinned_sep: GtkBox,
    unpinned_box: GtkBox,
    unpinned_slots: Rc<RefCell<Vec<AppSlotWidgets>>>,
    back_button: Option<Button>,
    close_button: Option<Button>,
}

pub fn build_ui(app: &Application, config: Config, custom_css_path: Option<PathBuf>) {
    let entries = desktop::scan_desktop_entries(&desktop::xdg_application_dirs());
    let pinned_apps = desktop::resolve_pinned_apps(&config.pinned, &entries);

    let css_provider = install_css(&config, custom_css_path.as_deref());

    let window = ApplicationWindow::builder()
        .application(app)
        .title("idock")
        .decorated(false)
        .resizable(false)
        .build();
    window.add_css_class("idock-window");

    let is_wayland = gdk::Display::default()
        .map(|d| d.backend().is_wayland())
        .unwrap_or(false);
    if is_wayland && gtk4_layer_shell::is_supported() {
        window.init_layer_shell();
        window.set_namespace(Some("idock"));
        let layer = match config.layer {
            LayerMode::Top => Layer::Top,
            LayerMode::Overlay => Layer::Overlay,
        };
        window.set_layer(layer);
        window.set_anchor(Edge::Bottom, true);
        // Never steal keyboard focus so Close Active Window and Back act on the active app.
        window.set_keyboard_mode(KeyboardMode::None);

        if config.exclusive_zone {
            window.auto_exclusive_zone_enable();
        }
        if let Some(ref connector) = config.monitor {
            if let Some(monitor) = find_monitor_by_connector(connector) {
                window.set_monitor(Some(&monitor));
            } else {
                eprintln!(
                    "idock: warning: monitor '{connector}' not found; letting compositor place dock"
                );
            }
        }
    } else {
        eprintln!(
            "idock: note: compositor does not support wlr-layer-shell; opening as normal window"
        );
    }

    let outer = GtkBox::new(Orientation::Horizontal, 0);
    outer.add_css_class("idock-outer");
    outer.set_halign(Align::Center);
    outer.set_valign(Align::End);

    let pill = GtkBox::new(Orientation::Horizontal, config.item_spacing);
    pill.add_css_class("idock-pill");
    pill.set_valign(Align::End);

    let state = Rc::new(RefCell::new(DockState {
        config: config.clone(),
        desktop_entries: entries,
        pinned_apps: pinned_apps.clone(),
        tracker: WindowTracker::default(),
        ipc_connected: false,
        unpinned_signature: Vec::new(),
    }));

    // Left: pinned app icons
    let pinned_box = GtkBox::new(Orientation::Horizontal, config.item_spacing);
    pinned_box.set_valign(Align::Center);
    let mut pinned_slots = Vec::with_capacity(pinned_apps.len());
    for resolved in &pinned_apps {
        let slot = create_app_slot(resolved, &config, &state);
        pinned_box.append(&slot.container);
        pinned_slots.push(AppSlotWidgets {
            app: resolved.clone(),
            button: slot.button,
            dot: slot.dot,
        });
    }
    pill.append(&pinned_box);

    // Optional middle: unpinned running applications
    let unpinned_sep = create_separator();
    unpinned_sep.set_visible(false);
    pill.append(&unpinned_sep);

    let unpinned_box = GtkBox::new(Orientation::Horizontal, config.item_spacing);
    unpinned_box.set_valign(Align::Center);
    unpinned_box.set_visible(false);
    pill.append(&unpinned_box);

    // Right: Back and Close Active Window action buttons
    let has_actions = config.show_back_button || config.show_close_button;
    if has_actions && (!pinned_apps.is_empty() || config.show_unpinned_running) {
        pill.append(&create_separator());
    }

    let actions_box = GtkBox::new(Orientation::Horizontal, config.item_spacing.max(6));
    actions_box.add_css_class("idock-actions-box");
    actions_box.set_valign(Align::Center);

    let icon_draw_size = (config.icon_size / 2).clamp(16, 26);

    let back_button = config.show_back_button.then(|| {
        let btn = Button::new();
        btn.add_css_class("idock-action-btn");
        btn.add_css_class("idock-back-btn");
        btn.set_focusable(false);
        btn.set_child(Some(&create_vector_icon(icon_draw_size, draw_back_icon)));
        if config.show_tooltips {
            btn.set_tooltip_text(Some(config.back_action.label()));
        }
        let state_ref = Rc::clone(&state);
        btn.connect_clicked(move |_| {
            let st = state_ref.borrow();
            actions::execute_back(&st.config, &st.tracker);
        });
        actions_box.append(&btn);
        btn
    });

    let close_button = config.show_close_button.then(|| {
        let btn = Button::new();
        btn.add_css_class("idock-action-btn");
        btn.add_css_class("idock-close-btn");
        btn.set_focusable(false);
        btn.set_child(Some(&create_vector_icon(icon_draw_size, draw_close_icon)));
        if config.show_tooltips {
            btn.set_tooltip_text(Some("Close Active Window"));
        }
        let state_ref = Rc::clone(&state);
        btn.connect_clicked(move |_| {
            let st = state_ref.borrow();
            actions::close_active_window(&st.tracker);
        });
        actions_box.append(&btn);
        btn
    });

    if has_actions {
        pill.append(&actions_box);
    }

    outer.append(&pill);
    window.set_child(Some(&outer));

    let widgets = Rc::new(DockWidgets {
        pinned_slots: Rc::new(RefCell::new(pinned_slots)),
        unpinned_sep,
        unpinned_box,
        unpinned_slots: Rc::new(RefCell::new(Vec::new())),
        back_button,
        close_button,
    });

    // React to system dark/light preference changes when theme = "auto".
    if config.theme == ThemeMode::Auto {
        if let Some(settings) = Settings::default() {
            let cfg_clone = config.clone();
            let provider_clone = css_provider.clone();
            settings.connect_gtk_application_prefer_dark_theme_notify(move |s| {
                let is_dark = style::resolve_is_dark(
                    cfg_clone.theme,
                    s.is_gtk_application_prefer_dark_theme(),
                );
                provider_clone.load_from_string(&style::generate_css(&cfg_clone, is_dark));
            });
        }
    }

    // Initial state sync before IPC connects.
    refresh_ui(&state, &widgets);

    // Start resilient niri IPC EventStream thread.
    let (tx, rx) = async_channel::unbounded::<IpcMessage>();
    niri::spawn_event_listener(niri::niri_socket_path(), tx);

    let state_ipc = Rc::clone(&state);
    let widgets_ipc = Rc::clone(&widgets);
    let logged_disconnect = Cell::new(false);
    glib::spawn_future_local(async move {
        while let Ok(msg) = rx.recv().await {
            match msg {
                IpcMessage::Connected => {
                    logged_disconnect.set(false);
                    state_ipc.borrow_mut().ipc_connected = true;
                }
                IpcMessage::Disconnected(reason) => {
                    if !logged_disconnect.replace(true) {
                        eprintln!("idock: niri IPC disconnected: {reason}");
                    }
                    state_ipc.borrow_mut().ipc_connected = false;
                }
                IpcMessage::Event(event) => {
                    state_ipc.borrow_mut().tracker.apply(event);
                }
            }
            refresh_ui(&state_ipc, &widgets_ipc);
        }
    });

    window.present();
}

struct CreatedSlot {
    container: GtkBox,
    button: Button,
    dot: GtkBox,
}

fn create_app_slot(
    resolved: &ResolvedApp,
    config: &Config,
    state: &Rc<RefCell<DockState>>,
) -> CreatedSlot {
    let container = GtkBox::new(Orientation::Vertical, 0);
    container.add_css_class("idock-app-slot");
    container.set_halign(Align::Center);
    container.set_valign(Align::End);

    let button = Button::new();
    button.add_css_class("idock-app-btn");
    button.set_focusable(false);
    button.set_child(Some(&load_app_icon(resolved, config.icon_size)));
    if config.show_tooltips {
        button.set_tooltip_text(Some(&resolved.name));
    }

    let dot = GtkBox::new(Orientation::Horizontal, 0);
    dot.add_css_class("idock-dot");
    dot.set_halign(Align::Center);
    dot.set_visible(config.show_running_dots);

    container.append(&button);
    container.append(&dot);

    // Left-click: cycle/focus matching running windows, or launch if none are running.
    let app_click = resolved.clone();
    let state_click = Rc::clone(state);
    button.connect_clicked(move |_| {
        let st = state_click.borrow();
        let matching: Vec<u64> = st
            .tracker
            .windows_matching(|id| app_click.matches_app_id(id))
            .into_iter()
            .map(|w| w.id)
            .collect();
        if let Some(target_id) = st.tracker.next_window_to_focus(&matching) {
            actions::focus_window(target_id);
        } else {
            actions::launch_app(
                &app_click.command,
                app_click.terminal,
                st.config.terminal.as_deref(),
            );
        }
    });

    // Right-click: native popover menu (Focus / New Window / Close).
    let gesture = GestureClick::builder().button(3).build();
    let app_menu = resolved.clone();
    let state_menu = Rc::clone(state);
    let btn_weak = button.downgrade();
    gesture.connect_pressed(move |_, _, _, _| {
        let Some(anchor) = btn_weak.upgrade() else {
            return;
        };
        show_app_popover(&anchor, &app_menu, &state_menu);
    });
    button.add_controller(gesture);

    CreatedSlot {
        container,
        button,
        dot,
    }
}

fn show_app_popover(anchor: &Button, app: &ResolvedApp, state: &Rc<RefCell<DockState>>) {
    let popover = Popover::new();
    popover.add_css_class("idock-popover");
    popover.set_has_arrow(true);
    popover.set_position(PositionType::Top);
    popover.set_parent(anchor);
    popover.set_autohide(true);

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
    let popover_ref = popover.clone();
    launch_btn.connect_clicked(move |_| {
        actions::launch_app(&cmd, is_term, term_pref.as_deref());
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
    popover.connect_closed(|p| {
        p.unparent();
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

fn refresh_ui(state: &Rc<RefCell<DockState>>, widgets: &Rc<DockWidgets>) {
    let (pinned_updates, focused_title, ipc_connected, show_tooltips, back_label, unpinned_rebuild) = {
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
            st.config.show_tooltips,
            st.config.back_action.label(),
            unpinned_rebuild,
        )
    };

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
        let mut slots = widgets.unpinned_slots.borrow_mut();
        slots.clear();
        let cfg = state.borrow().config.clone();
        for app in new_apps {
            let created = create_app_slot(&app, &cfg, state);
            widgets.unpinned_box.append(&created.container);
            slots.push(AppSlotWidgets {
                app,
                button: created.button,
                dot: created.dot,
            });
        }
        let visible = !slots.is_empty();
        widgets.unpinned_sep.set_visible(visible);
        widgets.unpinned_box.set_visible(visible);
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
        btn.set_sensitive(
            ipc_connected
                || !matches!(
                    state.borrow().config.back_action,
                    crate::config::BackAction::FocusPrevious
                        | crate::config::BackAction::ColumnLeft
                ),
        );
        if show_tooltips {
            btn.set_tooltip_text(Some(back_label));
        }
    }

    if let Some(ref btn) = widgets.close_button {
        let has_target = ipc_connected && focused_title.is_some();
        btn.set_sensitive(has_target);
        if show_tooltips {
            let tip = match (ipc_connected, focused_title) {
                (false, _) => "Close Active Window (waiting for niri IPC)".to_string(),
                (true, Some(name)) => format!("Close {name}"),
                (true, None) => "No active window".to_string(),
            };
            btn.set_tooltip_text(Some(&tip));
        }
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
        slot.button.set_tooltip_text(Some(&tip));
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

fn load_app_icon(app: &ResolvedApp, icon_size: i32) -> gtk4::Widget {
    if let Some(ref icon_spec) = app.icon {
        let path = Path::new(icon_spec);
        if path.is_absolute() && path.is_file() {
            let img = Image::from_file(path);
            img.set_pixel_size(icon_size);
            return img.upcast();
        }
    }

    if let Some(display) = gdk::Display::default() {
        let theme = gtk4::IconTheme::for_display(&display);
        let mut candidates: Vec<String> = Vec::new();
        if let Some(ref icon) = app.icon {
            candidates.push(icon.clone());
            candidates.push(icon.to_ascii_lowercase());
        }
        if let Some(ref desktop_id) = app.desktop_id {
            candidates.push(desktop_id.clone());
            candidates.push(desktop_id.to_ascii_lowercase());
        }
        for aid in &app.match_app_ids {
            candidates.push(aid.clone());
            candidates.push(aid.to_ascii_lowercase());
        }

        for candidate in candidates {
            if !candidate.is_empty() && theme.has_icon(&candidate) {
                let img = Image::from_icon_name(&candidate);
                img.set_pixel_size(icon_size);
                return img.upcast();
            }
        }
    }

    create_vector_icon(icon_size, draw_fallback_app_icon).upcast()
}

fn create_vector_icon<F>(size: i32, draw_fn: F) -> DrawingArea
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

fn draw_close_icon(area: &DrawingArea, cr: &gtk4::cairo::Context, width: i32, height: i32) {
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

fn draw_fallback_app_icon(_area: &DrawingArea, cr: &gtk4::cairo::Context, width: i32, height: i32) {
    let w = width as f64;
    let h = height as f64;
    let pad = w * 0.08;
    let rw = w - pad * 2.0;
    let rh = h - pad * 2.0;
    let r = rw * 0.24;

    rounded_rect(cr, pad, pad, rw, rh, r);
    cr.set_source_rgba(0.39, 0.45, 0.55, 0.42);
    let _ = cr.fill_preserve();
    cr.set_source_rgba(0.90, 0.93, 0.98, 0.48);
    cr.set_line_width(1.2);
    let _ = cr.stroke();

    let cell = rw * 0.22;
    let gap = rw * 0.10;
    let start_x = pad + (rw - (cell * 2.0 + gap)) / 2.0;
    let start_y = pad + (rh - (cell * 2.0 + gap)) / 2.0;
    let positions = [
        (start_x, start_y, 0.90),
        (start_x + cell + gap, start_y, 0.62),
        (start_x, start_y + cell + gap, 0.62),
        (start_x + cell + gap, start_y + cell + gap, 0.90),
    ];
    for (x, y, alpha) in positions {
        rounded_rect(cr, x, y, cell, cell, cell * 0.28);
        cr.set_source_rgba(0.97, 0.98, 1.0, alpha);
        let _ = cr.fill();
    }
}

fn rounded_rect(cr: &gtk4::cairo::Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 3.0 * PI / 2.0);
    cr.close_path();
}

fn install_css(config: &Config, custom_css_path: Option<&Path>) -> CssProvider {
    let prefer_dark = Settings::default()
        .map(|s| s.is_gtk_application_prefer_dark_theme())
        .unwrap_or(true);
    let is_dark = style::resolve_is_dark(config.theme, prefer_dark);

    let provider = CssProvider::new();
    provider.load_from_string(&style::generate_css(config, is_dark));

    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        if let Some(css_path) = custom_css_path {
            let user_provider = CssProvider::new();
            user_provider.load_from_path(css_path);
            gtk4::style_context_add_provider_for_display(
                &display,
                &user_provider,
                gtk4::STYLE_PROVIDER_PRIORITY_USER + 1,
            );
        }
    }

    provider
}

fn find_monitor_by_connector(connector: &str) -> Option<gdk::Monitor> {
    let display = gdk::Display::default()?;
    let monitors = display.monitors();
    for idx in 0..monitors.n_items() {
        if let Some(obj) = monitors.item(idx) {
            if let Ok(monitor) = obj.downcast::<gdk::Monitor>() {
                if monitor.connector().as_deref() == Some(connector) {
                    return Some(monitor);
                }
            }
        }
    }
    None
}
