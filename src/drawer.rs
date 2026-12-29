use crate::actions;
use crate::config::Config;
use crate::desktop::{self, ResolvedApp};
use crate::ui;
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    pango, Align, Application, ApplicationWindow, Box as GtkBox, Button, EventControllerFocus,
    EventControllerKey, FlowBox, GestureClick, InputPurpose, Label, Orientation, Overflow,
    PolicyType, PropagationPhase, ScrolledWindow, SearchEntry, SelectionMode,
};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone, Default)]
pub struct AppDrawer {
    window: Rc<RefCell<Option<glib::WeakRef<ApplicationWindow>>>>,
}

impl AppDrawer {
    pub fn close(&self) {
        let existing = self.window.borrow_mut().take();
        if let Some(existing) = existing.and_then(|w| w.upgrade()) {
            existing.close();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn toggle<FOpen, FClose, FLaunch>(
        &self,
        app: &Application,
        config: &Config,
        target_monitor: Option<&gdk::Monitor>,
        available_width: Option<i32>,
        scope_class: &str,
        on_open: FOpen,
        on_close: FClose,
        on_launch: FLaunch,
    ) where
        FOpen: FnOnce(),
        FClose: Fn() + 'static,
        FLaunch: Fn(&ResolvedApp) + 'static,
    {
        let existing = self.window.borrow_mut().take();
        if let Some(existing) = existing.and_then(|w| w.upgrade()) {
            existing.close();
            return;
        }

        let entries = desktop::scan_desktop_entries(&desktop::xdg_application_dirs());
        let apps = desktop::list_launchable_apps(&entries);
        let is_narrow = available_width.map(|w| w < 520).unwrap_or(false);
        let tile_icon_size = if is_narrow { 48 } else { 58 };

        let win = ApplicationWindow::builder()
            .application(app)
            .title("idock App Drawer")
            .decorated(false)
            .build();
        win.add_css_class("idock-drawer-window");
        win.add_css_class(scope_class);

        let is_wayland = gdk::Display::default()
            .map(|d| d.backend().is_wayland())
            .unwrap_or(false);
        let layer_shell_active = is_wayland && gtk4_layer_shell::is_supported();
        if layer_shell_active {
            win.init_layer_shell();
            win.set_namespace(Some("idock-drawer"));
            // Use Layer::Top (with exclusive_zone -1) so Squeekboard (also Top) isn't hidden beneath Overlay.
            win.set_layer(Layer::Top);
            win.set_anchor(Edge::Top, true);
            win.set_anchor(Edge::Bottom, true);
            win.set_anchor(Edge::Left, true);
            win.set_anchor(Edge::Right, true);
            // Cover the entire display including top bar / struts.
            win.set_exclusive_zone(-1);
            win.set_keyboard_mode(KeyboardMode::OnDemand);
            if let Some(mon) = target_monitor {
                win.set_monitor(Some(mon));
            } else {
                ui::apply_configured_monitor(&win, config.monitor.as_deref(), false);
            }
        } else {
            win.fullscreen();
        }

        let content = GtkBox::new(Orientation::Vertical, 0);
        content.add_css_class("idock-drawer-content");
        content.set_vexpand(true);
        content.set_hexpand(true);

        // Header: live search bar + circular close button
        let header = GtkBox::new(Orientation::Horizontal, 10);
        header.add_css_class("idock-drawer-header");
        header.set_halign(Align::Fill);

        let search = SearchEntry::new();
        search.add_css_class("idock-drawer-search");
        search.set_placeholder_text(Some("Search apps"));
        search.set_input_purpose(InputPurpose::FreeForm);
        search.set_can_focus(true);
        search.set_hexpand(true);
        header.append(&search);

        let close_btn = Button::new();
        close_btn.add_css_class("idock-drawer-close-btn");
        close_btn.add_css_class("circular");
        close_btn.set_halign(Align::Center);
        close_btn.set_valign(Align::Center);
        close_btn.set_focusable(!config.touch_mode);
        close_btn.set_child(Some(&ui::create_vector_icon(18, ui::draw_close_icon)));
        if config.show_tooltips && !config.touch_mode {
            close_btn.set_tooltip_text(Some("Close App Drawer"));
        } else {
            close_btn.set_has_tooltip(false);
        }
        let win_close = win.downgrade();
        close_btn.connect_clicked(move |_| {
            if let Some(w) = win_close.upgrade() {
                w.close();
            }
        });
        header.append(&close_btn);
        content.append(&header);

        // Main scrollable full-display grid
        let flow = FlowBox::new();
        flow.set_homogeneous(true);
        flow.set_selection_mode(SelectionMode::None);
        flow.set_min_children_per_line(if is_narrow { 3 } else { 4 });
        flow.set_max_children_per_line(if is_narrow { 4 } else { 8 });
        flow.set_column_spacing(if is_narrow { 6 } else { 14 });
        flow.set_row_spacing(if is_narrow { 10 } else { 16 });
        flow.set_valign(Align::Start);
        flow.set_halign(Align::Fill);
        flow.set_hexpand(true);

        let terminal_pref = config.terminal.clone();
        let icon_theme_override = config.icon_theme.clone();
        let on_launch = Rc::new(on_launch);
        let mut tiles: Vec<(gtk4::FlowBoxChild, ResolvedApp)> = Vec::with_capacity(apps.len());
        for resolved in apps {
            let tile = build_app_tile(
                &resolved,
                tile_icon_size,
                config.touch_mode,
                icon_theme_override.as_deref(),
                terminal_pref.clone(),
                Rc::clone(&on_launch),
                &win,
            );
            let child = gtk4::FlowBoxChild::new();
            child.set_focusable(false);
            child.set_child(Some(&tile));
            flow.append(&child);
            tiles.push((child, resolved));
        }

        let empty_label = Label::new(Some("No apps found"));
        empty_label.add_css_class("idock-drawer-empty");
        empty_label.set_halign(Align::Center);
        empty_label.set_valign(Align::Center);
        empty_label.set_visible(tiles.is_empty());

        let grid_holder = GtkBox::new(Orientation::Vertical, 0);
        grid_holder.set_hexpand(true);
        grid_holder.set_vexpand(true);
        grid_holder.append(&flow);
        grid_holder.append(&empty_label);

        let scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .kinetic_scrolling(true)
            .overlay_scrolling(true)
            .has_frame(false)
            .vexpand(true)
            .hexpand(true)
            .child(&grid_holder)
            .build();
        scroll.add_css_class("idock-drawer-scroll");
        content.append(&scroll);

        // Request exclusive keyboard focus and Squeekboard visibility when the user taps or focuses search.
        let osk_requested = Rc::new(Cell::new(false));
        let drawer_ready = Rc::new(Cell::new(false));
        let touch_mode = config.touch_mode;
        let show_osk_for_search = {
            let win_osk = win.downgrade();
            let osk_flag = Rc::clone(&osk_requested);
            let ready_flag = Rc::clone(&drawer_ready);
            move || {
                if !ready_flag.get() {
                    return;
                }
                if layer_shell_active {
                    if let Some(w) = win_osk.upgrade() {
                        w.set_keyboard_mode(KeyboardMode::Exclusive);
                    }
                }
                if touch_mode && !osk_flag.replace(true) {
                    set_squeekboard_visible(true);
                }
            }
        };

        let search_tap = GestureClick::new();
        search_tap.set_propagation_phase(PropagationPhase::Capture);
        let show_on_tap = show_osk_for_search.clone();
        let search_tap_ref = search.downgrade();
        search_tap.connect_pressed(move |_, _, _, _| {
            show_on_tap();
            if let Some(s) = search_tap_ref.upgrade() {
                let _ = s.grab_focus();
            }
        });
        search.add_controller(search_tap);

        let search_focus = EventControllerFocus::new();
        let show_on_focus = show_osk_for_search;
        search_focus.connect_enter(move |_| {
            show_on_focus();
        });
        let win_unfocus = win.downgrade();
        let osk_unfocus = Rc::clone(&osk_requested);
        search_focus.connect_leave(move |_| {
            if layer_shell_active {
                if let Some(w) = win_unfocus.upgrade() {
                    w.set_keyboard_mode(KeyboardMode::OnDemand);
                }
            }
            if osk_unfocus.replace(false) {
                set_squeekboard_visible(false);
            }
        });
        search.add_controller(search_focus);

        // Live search filter + Enter launches first visible match.
        let tiles_rc = Rc::new(tiles);
        let tiles_filter = Rc::clone(&tiles_rc);
        let empty_filter = empty_label.clone();
        search.connect_search_changed(move |entry| {
            let query = entry.text().trim().to_ascii_lowercase();
            let mut visible_count = 0usize;
            for (child, app) in tiles_filter.iter() {
                let matches = query.is_empty()
                    || app.name.to_ascii_lowercase().contains(&query)
                    || app
                        .desktop_id
                        .as_deref()
                        .map(|id| id.to_ascii_lowercase().contains(&query))
                        .unwrap_or(false)
                    || app
                        .command
                        .first()
                        .map(|cmd| cmd.to_ascii_lowercase().contains(&query))
                        .unwrap_or(false);
                child.set_visible(matches);
                if matches {
                    visible_count += 1;
                }
            }
            empty_filter.set_visible(visible_count == 0);
        });

        let tiles_enter = Rc::clone(&tiles_rc);
        let win_enter = win.downgrade();
        let term_enter = config.terminal.clone();
        let on_launch_enter = Rc::clone(&on_launch);
        search.connect_activate(move |_| {
            if let Some((_, app)) = tiles_enter.iter().find(|(child, _)| child.is_visible()) {
                actions::launch_app(&app.command, app.terminal, term_enter.as_deref());
                on_launch_enter(app);
                if let Some(w) = win_enter.upgrade() {
                    w.close();
                }
            }
        });

        // Pressing Escape dismisses the drawer (capture phase ensures it works with SearchEntry focused).
        let keys = EventControllerKey::new();
        keys.set_propagation_phase(PropagationPhase::Capture);
        let win_esc = win.downgrade();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                if let Some(w) = win_esc.upgrade() {
                    w.close();
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        win.add_controller(keys);

        // Tapping empty background area around or below the grid closes the drawer.
        let bg_tap = GestureClick::new();
        let win_bg = win.downgrade();
        let holder_pick = grid_holder.clone();
        bg_tap.connect_released(move |_, _, x, y| {
            let hit_button = holder_pick
                .pick(x, y, gtk4::PickFlags::DEFAULT)
                .map(|w| w.is::<Button>() || w.ancestor(Button::static_type()).is_some())
                .unwrap_or(false);
            if !hit_button {
                if let Some(w) = win_bg.upgrade() {
                    w.close();
                }
            }
        });
        grid_holder.add_controller(bg_tap);

        win.set_child(Some(&content));

        let slot = Rc::clone(&self.window);
        let osk_destroy = Rc::clone(&osk_requested);
        win.connect_destroy(move |_| {
            if osk_destroy.replace(false) {
                set_squeekboard_visible(false);
            }
            if let Ok(mut guard) = slot.try_borrow_mut() {
                guard.take();
            }
            on_close();
        });

        *self.window.borrow_mut() = Some(win.downgrade());
        on_open();
        win.present();
        // Avoid auto-popping the OSK on open; tapping the search bar focuses it and summons Squeekboard.
        if config.touch_mode {
            gtk4::prelude::GtkWindowExt::set_focus(&win, None::<&gtk4::Widget>);
        }
        drawer_ready.set(true);
    }
}

/// Best-effort async D-Bus toggle for Squeekboard (`sm.puri.OSK0.SetVisible`).
/// Silently ignored when no session bus or Squeekboard service is running.
fn set_squeekboard_visible(visible: bool) {
    gio::bus_get(gio::BusType::Session, gio::Cancellable::NONE, move |res| {
        let Ok(conn) = res else {
            return;
        };
        let params = (visible,).to_variant();
        conn.call(
            Some("sm.puri.OSK0"),
            "/sm/puri/OSK0",
            "sm.puri.OSK0",
            "SetVisible",
            Some(&params),
            None,
            gio::DBusCallFlags::NONE,
            500,
            gio::Cancellable::NONE,
            |_| {},
        );
    });
}

fn build_app_tile<FLaunch>(
    app: &ResolvedApp,
    icon_size: i32,
    touch_mode: bool,
    icon_theme_override: Option<&str>,
    terminal_pref: Option<String>,
    on_launch: Rc<FLaunch>,
    drawer_window: &ApplicationWindow,
) -> Button
where
    FLaunch: Fn(&ResolvedApp) + 'static,
{
    let vbox = GtkBox::new(Orientation::Vertical, 2);
    vbox.set_halign(Align::Center);
    vbox.set_valign(Align::Start);

    let icon = ui::load_app_icon_for_theme(app, icon_size, icon_theme_override);
    let icon_widget = icon.widget();
    icon_widget.set_halign(Align::Center);
    icon_widget.set_valign(Align::Center);

    let icon_clip = GtkBox::new(Orientation::Horizontal, 0);
    icon_clip.add_css_class("idock-app-icon-clip");
    icon_clip.set_overflow(Overflow::Hidden);
    icon_clip.set_halign(Align::Center);
    icon_clip.set_valign(Align::Center);
    icon_clip.set_hexpand(true);
    icon_clip.set_vexpand(true);
    icon_clip.append(icon_widget);

    let icon_orb = GtkBox::new(Orientation::Horizontal, 0);
    icon_orb.add_css_class("idock-drawer-icon-orb");
    icon_orb.set_halign(Align::Center);
    icon_orb.set_valign(Align::Center);
    icon_orb.append(&icon_clip);
    vbox.append(&icon_orb);

    let label = Label::new(Some(&app.name));
    label.add_css_class("idock-drawer-label");
    label.set_justify(gtk4::Justification::Center);
    label.set_wrap(true);
    label.set_wrap_mode(pango::WrapMode::WordChar);
    label.set_max_width_chars(11);
    label.set_lines(2);
    label.set_ellipsize(pango::EllipsizeMode::End);
    label.set_halign(Align::Center);
    vbox.append(&label);

    let btn = Button::new();
    btn.add_css_class("idock-drawer-tile");
    btn.set_focusable(!touch_mode);
    btn.set_has_tooltip(false);
    btn.set_child(Some(&vbox));

    let app_launch = app.clone();
    let win_weak = drawer_window.downgrade();
    btn.connect_clicked(move |_| {
        actions::launch_app(
            &app_launch.command,
            app_launch.terminal,
            terminal_pref.as_deref(),
        );
        on_launch(&app_launch);
        if let Some(w) = win_weak.upgrade() {
            w.close();
        }
    });

    btn
}
