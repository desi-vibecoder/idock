use crate::config::Config;
use crate::system_stats::{self, MagicVars, StatsCollector};
use crate::tray::{TrayItem, TrayManager, TrayMenuEntry};
use crate::ui;
use gtk4::gdk;
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    pango, Align, Application, ApplicationWindow, Box as GtkBox, Button, Calendar, DrawingArea,
    EventControllerKey, FlowBox, GestureClick, Image, Label, Orientation, Overflow, PolicyType,
    Popover, PositionType, ScrolledWindow, SelectionMode, Separator,
};
use gtk4_layer_shell::{KeyboardMode, Layer, LayerShell};
use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Default)]
pub struct TrayPopup {
    popover: Rc<RefCell<Option<glib::WeakRef<Popover>>>>,
    calendar_win: Rc<RefCell<Option<glib::WeakRef<ApplicationWindow>>>>,
}

impl TrayPopup {
    pub fn close(&self) {
        let existing = self.popover.borrow_mut().take();
        if let Some(p) = existing.and_then(|w| w.upgrade()) {
            p.popdown();
        }
        let cal = self.calendar_win.borrow_mut().take();
        if let Some(w) = cal.and_then(|w| w.upgrade()) {
            w.close();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn toggle<FOpen, FClose>(
        &self,
        app: &Application,
        anchor: &Button,
        config: &Config,
        target_monitor: Option<&gdk::Monitor>,
        scope_class: &str,
        available_width: Option<i32>,
        stats_collector: Rc<RefCell<StatsCollector>>,
        tray_manager: TrayManager,
        on_open: FOpen,
        on_close: FClose,
    ) where
        FOpen: FnOnce(),
        FClose: Fn() + 'static,
    {
        let existing = self.popover.borrow_mut().take();
        if let Some(p) = existing.and_then(|w| w.upgrade()) {
            p.popdown();
            return;
        }

        let is_compact = available_width.map(|w| w < 440).unwrap_or(false);
        let popover_width = if is_compact { 276 } else { 316 };
        let menu_max_height = if is_compact { 240 } else { 300 };

        let popover = Popover::new();
        popover.add_css_class("idock-popover");
        popover.add_css_class("idock-tray-popover");
        popover.add_css_class(scope_class);
        popover.set_has_arrow(true);
        popover.set_position(PositionType::Top);
        popover.set_parent(anchor);
        popover.set_autohide(true);

        let wrapper = GtkBox::new(Orientation::Vertical, 0);
        wrapper.set_size_request(popover_width, -1);

        let root = GtkBox::new(Orientation::Vertical, 8);
        root.add_css_class("idock-tray-root");

        // Header row 1: title + battery/AC badge
        let header = GtkBox::new(Orientation::Horizontal, 8);
        header.add_css_class("idock-tray-header");
        let title = Label::new(Some("System & Tray"));
        title.add_css_class("idock-tray-title");
        title.set_halign(Align::Start);
        title.set_hexpand(true);
        header.append(&title);

        let bat_badge = Label::new(None);
        bat_badge.add_css_class("idock-tray-badge");
        bat_badge.set_visible(false);
        header.append(&bat_badge);
        root.append(&header);

        // Header row 2: live clock pill + clickable configurable weekday/date pill on the right
        let now_unix = system_stats::current_unix_time();
        let time_row = GtkBox::new(Orientation::Horizontal, 6);
        time_row.add_css_class("idock-tray-time-row");

        let clock_label = Label::new(Some(&system_stats::format_clock_hms(now_unix)));
        clock_label.add_css_class("idock-tray-clock");
        time_row.append(&clock_label);

        let date_format = config.date_format.clone();
        let date_btn = if config.show_date {
            let lbl = Label::new(Some(&system_stats::format_date_custom(
                now_unix,
                &date_format,
            )));
            lbl.set_ellipsize(pango::EllipsizeMode::End);

            let btn = Button::new();
            btn.add_css_class("idock-tray-date-btn");
            btn.set_focusable(false);
            btn.set_child(Some(&lbl));
            if config.show_tooltips && !config.touch_mode {
                btn.set_tooltip_text(Some("Open Calendar"));
            }

            let app_cal = app.clone();
            let cal_slot = Rc::clone(&self.calendar_win);
            let mon_cal = target_monitor.cloned();
            let scope_cal = scope_class.to_string();
            let touch_cal = config.touch_mode;
            let pop_cal = popover.downgrade();
            btn.connect_clicked(move |_| {
                if let Some(p) = pop_cal.upgrade() {
                    p.popdown();
                }
                open_calendar_window(
                    &app_cal,
                    &cal_slot,
                    mon_cal.as_ref(),
                    &scope_cal,
                    touch_cal,
                    system_stats::current_unix_time(),
                );
            });
            time_row.append(&btn);
            Some(lbl)
        } else {
            None
        };
        root.append(&time_row);

        let show_tooltips = config.show_tooltips && !config.touch_mode;
        let stats_widgets = if config.stats_enabled {
            let orb_spacing = if is_compact { 8 } else { 10 };
            let orb_grid = GtkBox::new(Orientation::Vertical, orb_spacing);
            orb_grid.add_css_class("idock-stat-orb-grid");
            orb_grid.set_halign(Align::Center);

            let row1 = GtkBox::new(Orientation::Horizontal, orb_spacing);
            row1.set_halign(Align::Center);
            let row2 = GtkBox::new(Orientation::Horizontal, orb_spacing);
            row2.set_halign(Align::Center);
            row2.set_visible(false);
            orb_grid.append(&row1);
            orb_grid.append(&row2);

            let cpu_orb = make_stat_orb("CPU", is_compact, draw_cpu_icon);
            let ram_orb = make_stat_orb("RAM", is_compact, draw_ram_icon);
            let disk_orb = make_stat_orb("Disk", is_compact, draw_disk_icon);
            let temp_orb = make_stat_orb("Temp", is_compact, draw_temp_icon);
            let net_orb = make_net_orb(is_compact);

            // Collapsible metadata stack exposing idock_config_dir, idock_cmd, idock_executable
            let meta_box = GtkBox::new(Orientation::Vertical, 3);
            meta_box.add_css_class("idock-stack-card");
            meta_box.set_visible(false);
            let cfg_dir_lbl = make_meta_label("config");
            let cmd_lbl = make_meta_label("cmd");
            let exe_lbl = make_meta_label("exe");
            meta_box.append(&cfg_dir_lbl);
            meta_box.append(&cmd_lbl);
            meta_box.append(&exe_lbl);

            let meta_toggle = Button::with_label("Variables & Paths ▾");
            meta_toggle.add_css_class("idock-tray-meta-toggle");
            meta_toggle.set_halign(Align::Start);
            meta_toggle.set_focusable(false);
            let meta_ref = meta_box.clone();
            meta_toggle.connect_clicked(move |btn| {
                let show = !meta_ref.is_visible();
                meta_ref.set_visible(show);
                btn.set_label(if show {
                    "Variables & Paths ▴"
                } else {
                    "Variables & Paths ▾"
                });
            });

            root.append(&orb_grid);
            root.append(&meta_toggle);
            root.append(&meta_box);

            let sw = StatsWidgets {
                row1,
                row2,
                layout_key: Rc::new(Cell::new(None)),
                bat_badge,
                cpu_orb,
                ram_orb,
                disk_orb,
                temp_orb,
                net_orb,
                show_tooltips,
                cfg_dir_lbl,
                cmd_lbl,
                exe_lbl,
            };
            relayout_stat_rows(&sw, true, false);
            Some(sw)
        } else {
            None
        };

        // Background Apps (StatusNotifierItem system tray) Control Center bubble grid
        let tray_section = if config.enable_system_tray {
            let sep = Separator::new(Orientation::Horizontal);
            sep.add_css_class("idock-tray-sep");
            root.append(&sep);

            let tray_header = GtkBox::new(Orientation::Horizontal, 6);
            let tray_title = Label::new(Some("Background Apps"));
            tray_title.add_css_class("idock-tray-section-label");
            tray_title.set_halign(Align::Start);
            tray_title.set_hexpand(true);
            tray_header.append(&tray_title);

            let tray_count = Label::new(Some("0"));
            tray_count.add_css_class("idock-tray-count");
            tray_header.append(&tray_count);
            root.append(&tray_header);

            let tray_pod = GtkBox::new(Orientation::Vertical, 0);
            tray_pod.add_css_class("idock-tray-grid-pod");

            let tray_grid = FlowBox::new();
            tray_grid.add_css_class("idock-tray-grid");
            if is_compact {
                tray_grid.add_css_class("compact");
            }
            tray_grid.set_homogeneous(true);
            tray_grid.set_selection_mode(SelectionMode::None);
            tray_grid.set_min_children_per_line(4);
            tray_grid.set_max_children_per_line(4);
            tray_grid.set_column_spacing(if is_compact { 6 } else { 8 });
            tray_grid.set_row_spacing(10);
            tray_grid.set_halign(Align::Fill);
            tray_grid.set_valign(Align::Start);

            let tray_empty = Label::new(Some("No background tray apps"));
            tray_empty.add_css_class("idock-tray-empty");
            tray_empty.set_halign(Align::Center);
            tray_empty.set_visible(false);

            tray_pod.append(&tray_grid);
            tray_pod.append(&tray_empty);

            let tray_scroll = ScrolledWindow::builder()
                .hscrollbar_policy(PolicyType::Never)
                .vscrollbar_policy(PolicyType::Automatic)
                .propagate_natural_height(true)
                .max_content_height(if is_compact { 190 } else { 220 })
                .has_frame(false)
                .child(&tray_pod)
                .build();
            tray_scroll.add_css_class("idock-tray-scroll");
            root.append(&tray_scroll);

            Some((tray_grid, tray_empty, tray_count))
        } else {
            None
        };

        // In-place menu view (supports nested submenus such as nm-applet Available Networks
        // without spawning clipped nested popovers on Wayland or small phone screens).
        let menu_view = GtkBox::new(Orientation::Vertical, 8);
        menu_view.add_css_class("idock-tray-root");
        menu_view.set_visible(false);

        let menu_header = GtkBox::new(Orientation::Horizontal, 8);
        menu_header.add_css_class("idock-tray-header");

        let back_btn = Button::with_label("‹");
        back_btn.add_css_class("idock-tray-back-btn");
        back_btn.add_css_class("circular");
        back_btn.set_valign(Align::Center);
        back_btn.set_focusable(false);
        menu_header.append(&back_btn);

        let menu_title = Label::new(None);
        menu_title.add_css_class("idock-tray-title");
        menu_title.set_halign(Align::Start);
        menu_title.set_hexpand(true);
        menu_title.set_ellipsize(pango::EllipsizeMode::End);
        menu_header.append(&menu_title);
        menu_view.append(&menu_header);

        let menu_sep = Separator::new(Orientation::Horizontal);
        menu_sep.add_css_class("idock-tray-sep");
        menu_view.append(&menu_sep);

        let menu_list = GtkBox::new(Orientation::Vertical, 3);
        menu_list.add_css_class("idock-tray-apps-list");

        let menu_scroll = ScrolledWindow::builder()
            .hscrollbar_policy(PolicyType::Never)
            .vscrollbar_policy(PolicyType::Automatic)
            .propagate_natural_height(true)
            .max_content_height(menu_max_height)
            .has_frame(false)
            .child(&menu_list)
            .build();
        menu_scroll.add_css_class("idock-tray-scroll");
        menu_view.append(&menu_scroll);

        wrapper.append(&root);
        wrapper.append(&menu_view);
        popover.set_child(Some(&wrapper));

        let alive = Rc::new(Cell::new(true));
        let stats_interval_secs = (config.stats_interval_ms as f64 / 1000.0).max(0.25);

        let nav = Rc::new(MenuNav {
            home_view: root.downgrade(),
            menu_view: menu_view.downgrade(),
            menu_title: menu_title.downgrade(),
            menu_list: menu_list.downgrade(),
            popover: popover.downgrade(),
            manager: tray_manager.clone(),
            alive: Rc::clone(&alive),
            request_gen: Cell::new(0),
            active_item: RefCell::new(None),
            stack: RefCell::new(Vec::new()),
            is_primary_click: Cell::new(true),
        });

        let nav_back = Rc::downgrade(&nav);
        back_btn.connect_clicked(move |_| {
            if let Some(n) = nav_back.upgrade() {
                n.go_back();
            }
        });

        if let Some(ref sw) = stats_widgets {
            let initial = stats_collector.borrow_mut().collect();
            update_stats_widgets(sw, &initial, stats_interval_secs);

            let alive_stats = Rc::clone(&alive);
            let collector_stats = Rc::clone(&stats_collector);
            let sw_stats = sw.clone();
            glib::timeout_add_local(Duration::from_millis(config.stats_interval_ms), move || {
                if !alive_stats.get() {
                    return glib::ControlFlow::Break;
                }
                let snap = collector_stats.borrow_mut().collect();
                update_stats_widgets(&sw_stats, &snap, stats_interval_secs);
                glib::ControlFlow::Continue
            });
        }

        // Lightweight 1s clock + date update matching Eww's EWW_TIME cadence.
        let alive_time = Rc::clone(&alive);
        let collector_time = Rc::clone(&stats_collector);
        let clock_ref = clock_label.clone();
        let date_ref = date_btn.clone();
        glib::timeout_add_local(Duration::from_millis(config.time_interval_ms), move || {
            if !alive_time.get() {
                return glib::ControlFlow::Break;
            }
            let unix = collector_time.borrow_mut().collect_time_only();
            clock_ref.set_text(&system_stats::format_clock_hms(unix));
            if let Some(ref lbl) = date_ref {
                lbl.set_text(&system_stats::format_date_custom(unix, &date_format));
            }
            glib::ControlFlow::Continue
        });

        if let Some((tray_grid, tray_empty, tray_count)) = tray_section {
            let show_tooltips = config.show_tooltips && !config.touch_mode;
            let rebuild_tray = {
                let tray_grid = tray_grid.clone();
                let tray_empty = tray_empty.clone();
                let tray_count = tray_count.clone();
                let mgr = tray_manager.clone();
                let parent_pop = popover.downgrade();
                let nav_weak = Rc::downgrade(&nav);
                let alive_check = Rc::clone(&alive);
                move || {
                    if !alive_check.get() {
                        return;
                    }
                    populate_tray_grid(
                        &tray_grid,
                        &tray_empty,
                        &tray_count,
                        &mgr,
                        &parent_pop,
                        &nav_weak,
                        is_compact,
                        show_tooltips,
                    );
                }
            };
            rebuild_tray();
            tray_manager.add_listener(rebuild_tray);
        }

        let slot = Rc::clone(&self.popover);
        let alive_close = Rc::clone(&alive);
        let nav_close = Rc::clone(&nav);
        popover.connect_closed(move |p| {
            alive_close.set(false);
            nav_close.close_all();
            if let Ok(mut guard) = slot.try_borrow_mut() {
                guard.take();
            }
            p.unparent();
            on_close();
        });

        *self.popover.borrow_mut() = Some(popover.downgrade());
        on_open();
        popover.popup();
    }
}

#[derive(Clone)]
struct StatOrb {
    container: GtkBox,
    value: Label,
}

#[derive(Clone)]
struct NetOrb {
    container: GtkBox,
    down_lbl: Label,
    up_lbl: Label,
}

#[derive(Clone)]
struct StatsWidgets {
    row1: GtkBox,
    row2: GtkBox,
    layout_key: Rc<Cell<Option<(bool, bool)>>>,
    bat_badge: Label,
    cpu_orb: StatOrb,
    ram_orb: StatOrb,
    disk_orb: StatOrb,
    temp_orb: StatOrb,
    net_orb: NetOrb,
    show_tooltips: bool,
    cfg_dir_lbl: Label,
    cmd_lbl: Label,
    exe_lbl: Label,
}

fn make_stat_orb<F>(name: &str, is_compact: bool, draw_icon: F) -> StatOrb
where
    F: Fn(&DrawingArea, &gtk4::cairo::Context, i32, i32) + 'static,
{
    let container = GtkBox::new(Orientation::Vertical, 0);
    container.add_css_class("idock-stat-orb");
    if is_compact {
        container.add_css_class("compact");
    }
    container.set_halign(Align::Center);
    container.set_valign(Align::Center);

    let inner = GtkBox::new(Orientation::Vertical, 1);
    inner.set_halign(Align::Center);
    inner.set_valign(Align::Center);
    inner.set_vexpand(true);

    let icon_size = if is_compact { 15 } else { 17 };
    let icon = ui::create_vector_icon(icon_size, draw_icon);
    icon.add_css_class("idock-stat-orb-icon");

    let value = Label::new(Some("—"));
    value.add_css_class("idock-stat-orb-val");
    value.set_halign(Align::Center);

    let lbl = Label::new(Some(name));
    lbl.add_css_class("idock-stat-orb-name");
    lbl.set_halign(Align::Center);

    inner.append(&icon);
    inner.append(&value);
    inner.append(&lbl);
    container.append(&inner);

    StatOrb { container, value }
}

fn make_net_orb(is_compact: bool) -> NetOrb {
    let container = GtkBox::new(Orientation::Vertical, 0);
    container.add_css_class("idock-stat-orb");
    container.add_css_class("idock-net-orb");
    if is_compact {
        container.add_css_class("compact");
    }
    container.set_halign(Align::Center);
    container.set_valign(Align::Center);

    let inner = GtkBox::new(Orientation::Vertical, 1);
    inner.set_halign(Align::Center);
    inner.set_valign(Align::Center);
    inner.set_vexpand(true);

    let down_lbl = Label::new(Some("↓ 0B"));
    down_lbl.add_css_class("idock-net-orb-val");
    down_lbl.set_halign(Align::Center);

    let up_lbl = Label::new(Some("↑ 0B"));
    up_lbl.add_css_class("idock-net-orb-val");
    up_lbl.set_halign(Align::Center);

    let lbl = Label::new(Some("NET"));
    lbl.add_css_class("idock-stat-orb-name");
    lbl.set_halign(Align::Center);

    inner.append(&down_lbl);
    inner.append(&up_lbl);
    inner.append(&lbl);
    container.append(&inner);

    NetOrb {
        container,
        down_lbl,
        up_lbl,
    }
}

fn relayout_stat_rows(sw: &StatsWidgets, has_disk: bool, has_temp: bool) {
    let key = (has_disk, has_temp);
    if sw.layout_key.get() == Some(key) {
        return;
    }
    sw.layout_key.set(Some(key));

    // Detach before re-adding so row transitions never drop or duplicate widgets.
    clear_box(&sw.row1);
    clear_box(&sw.row2);

    let mut visible: Vec<GtkBox> = vec![sw.cpu_orb.container.clone(), sw.ram_orb.container.clone()];
    if has_disk {
        visible.push(sw.disk_orb.container.clone());
    }
    if has_temp {
        visible.push(sw.temp_orb.container.clone());
    }
    visible.push(sw.net_orb.container.clone());

    if visible.len() <= 4 {
        for orb in &visible {
            sw.row1.append(orb);
        }
        sw.row2.set_visible(false);
    } else {
        for orb in &visible[..3] {
            sw.row1.append(orb);
        }
        for orb in &visible[3..] {
            sw.row2.append(orb);
        }
        sw.row2.set_visible(true);
    }
}

fn format_percent_compact(val: f64) -> String {
    let clamped = val.clamp(0.0, 100.0);
    if clamped > 0.0 && clamped < 10.0 {
        format!("{clamped:.1}%")
    } else {
        format!("{clamped:.0}%")
    }
}

fn set_orb_tooltip(widget: &GtkBox, enabled: bool, text: &str) {
    if enabled {
        widget.set_tooltip_text(Some(text));
    } else {
        widget.set_has_tooltip(false);
    }
}

fn draw_cpu_icon(area: &DrawingArea, cr: &gtk4::cairo::Context, width: i32, height: i32) {
    let fg = area.color();
    let w = width as f64;
    let h = height as f64;
    let s = w.min(h);
    cr.set_source_rgba(
        fg.red() as f64,
        fg.green() as f64,
        fg.blue() as f64,
        fg.alpha() as f64,
    );
    cr.set_line_width((s * 0.09).clamp(1.2, 1.8));
    cr.set_line_cap(gtk4::cairo::LineCap::Round);

    let pad = s * 0.25;
    let body = s - pad * 2.0;
    cr.rectangle(pad, pad, body, body);
    let _ = cr.stroke();

    let inner_pad = s * 0.39;
    let inner = s - inner_pad * 2.0;
    cr.rectangle(inner_pad, inner_pad, inner, inner);
    let _ = cr.fill();

    for offset in [0.36, 0.64] {
        let p = s * offset;
        // Top & bottom pins
        cr.move_to(p, s * 0.11);
        cr.line_to(p, pad);
        cr.move_to(p, s - pad);
        cr.line_to(p, s * 0.89);
        // Left & right pins
        cr.move_to(s * 0.11, p);
        cr.line_to(pad, p);
        cr.move_to(s - pad, p);
        cr.line_to(s * 0.89, p);
    }
    let _ = cr.stroke();
}

fn draw_ram_icon(area: &DrawingArea, cr: &gtk4::cairo::Context, width: i32, height: i32) {
    let fg = area.color();
    let w = width as f64;
    let h = height as f64;
    let s = w.min(h);
    cr.set_source_rgba(
        fg.red() as f64,
        fg.green() as f64,
        fg.blue() as f64,
        fg.alpha() as f64,
    );
    cr.set_line_width((s * 0.09).clamp(1.2, 1.8));
    cr.set_line_cap(gtk4::cairo::LineCap::Round);

    cr.rectangle(s * 0.12, s * 0.28, s * 0.76, s * 0.38);
    let _ = cr.stroke();

    for x in [0.24, 0.44, 0.64] {
        cr.rectangle(s * x, s * 0.38, s * 0.12, s * 0.18);
    }
    let _ = cr.fill();

    for x in [0.22, 0.38, 0.54, 0.70] {
        cr.move_to(s * x, s * 0.66);
        cr.line_to(s * x, s * 0.79);
    }
    let _ = cr.stroke();
}

fn draw_disk_icon(area: &DrawingArea, cr: &gtk4::cairo::Context, width: i32, height: i32) {
    let fg = area.color();
    let w = width as f64;
    let h = height as f64;
    let s = w.min(h);
    cr.set_source_rgba(
        fg.red() as f64,
        fg.green() as f64,
        fg.blue() as f64,
        fg.alpha() as f64,
    );
    cr.set_line_width((s * 0.09).clamp(1.2, 1.8));
    cr.set_line_cap(gtk4::cairo::LineCap::Round);
    cr.set_line_join(gtk4::cairo::LineJoin::Round);

    cr.rectangle(s * 0.18, s * 0.18, s * 0.64, s * 0.64);
    let _ = cr.stroke();

    cr.arc(s * 0.50, s * 0.45, s * 0.17, 0.0, 2.0 * PI);
    let _ = cr.stroke();

    cr.arc(s * 0.50, s * 0.45, s * 0.045, 0.0, 2.0 * PI);
    let _ = cr.fill();

    cr.move_to(s * 0.30, s * 0.71);
    cr.line_to(s * 0.70, s * 0.71);
    let _ = cr.stroke();
}

fn draw_temp_icon(area: &DrawingArea, cr: &gtk4::cairo::Context, width: i32, height: i32) {
    let fg = area.color();
    let w = width as f64;
    let h = height as f64;
    let s = w.min(h);
    cr.set_source_rgba(
        fg.red() as f64,
        fg.green() as f64,
        fg.blue() as f64,
        fg.alpha() as f64,
    );
    cr.set_line_width((s * 0.09).clamp(1.2, 1.8));
    cr.set_line_cap(gtk4::cairo::LineCap::Round);

    let cx = s * 0.50;
    cr.move_to(cx - s * 0.10, s * 0.60);
    cr.line_to(cx - s * 0.10, s * 0.22);
    cr.arc(cx, s * 0.22, s * 0.10, PI, 2.0 * PI);
    cr.line_to(cx + s * 0.10, s * 0.60);
    let _ = cr.stroke();

    cr.arc(cx, s * 0.71, s * 0.16, 0.0, 2.0 * PI);
    let _ = cr.fill();

    cr.move_to(cx, s * 0.36);
    cr.line_to(cx, s * 0.64);
    let _ = cr.stroke();
}

fn make_meta_label(key: &str) -> Label {
    let lbl = Label::new(Some(&format!("{key}: —")));
    lbl.add_css_class("idock-stack-detail");
    lbl.set_halign(Align::Start);
    lbl.set_selectable(true);
    lbl.set_ellipsize(pango::EllipsizeMode::Middle);
    lbl
}

fn update_stats_widgets(sw: &StatsWidgets, vars: &MagicVars, interval_secs: f64) {
    // CPU
    let core_count = vars.idock_cpu.cores.len();
    let avg_freq = if core_count > 0 {
        let sum: u64 = vars.idock_cpu.cores.iter().map(|c| c.freq).sum();
        sum / core_count as u64
    } else {
        0
    };
    sw.cpu_orb
        .value
        .set_text(&format_percent_compact(vars.idock_cpu.avg));
    let cpu_tip = if avg_freq > 0 {
        format!(
            "CPU {:.1}% · {core_count} cores · {avg_freq} MHz",
            vars.idock_cpu.avg
        )
    } else {
        format!("CPU {:.1}% · {core_count} cores", vars.idock_cpu.avg)
    };
    set_orb_tooltip(&sw.cpu_orb.container, sw.show_tooltips, &cpu_tip);

    // RAM
    sw.ram_orb
        .value
        .set_text(&format_percent_compact(vars.idock_ram.used_mem_perc));
    let mut ram_tip = format!(
        "RAM {:.1}% · {} / {}",
        vars.idock_ram.used_mem_perc,
        system_stats::format_bytes_short(vars.idock_ram.used_mem),
        system_stats::format_bytes_short(vars.idock_ram.total_mem)
    );
    if vars.idock_ram.total_swap > 0 {
        let swap_used = vars
            .idock_ram
            .total_swap
            .saturating_sub(vars.idock_ram.free_swap);
        ram_tip.push_str(&format!(
            " · swap {}",
            system_stats::format_bytes_short(swap_used)
        ));
    }
    set_orb_tooltip(&sw.ram_orb.container, sw.show_tooltips, &ram_tip);

    // Disk (prefer "/", otherwise first mount)
    let disk_opt = vars
        .idock_disk
        .get_key_value("/")
        .or_else(|| vars.idock_disk.iter().next());
    let has_disk = disk_opt.is_some();
    if let Some((mount, disk)) = disk_opt {
        sw.disk_orb
            .value
            .set_text(&format_percent_compact(disk.used_perc));
        let extra = vars.idock_disk.len().saturating_sub(1);
        let extra_suffix = if extra > 0 {
            format!(" (+{extra} more)")
        } else {
            String::new()
        };
        let disk_tip = format!(
            "Disk {:.1}% · {mount} · {} / {}{extra_suffix}",
            disk.used_perc,
            system_stats::format_bytes_short(disk.used),
            system_stats::format_bytes_short(disk.total)
        );
        set_orb_tooltip(&sw.disk_orb.container, sw.show_tooltips, &disk_tip);
    }

    // Battery badge
    if !vars.idock_battery.batteries.is_empty() {
        let icon = if vars.idock_battery.plugged {
            "⚡"
        } else {
            "🔋"
        };
        sw.bat_badge
            .set_text(&format!("{icon} {:.0}%", vars.idock_battery.total_avg));
        sw.bat_badge.set_visible(true);
    } else {
        sw.bat_badge.set_visible(false);
    }

    // Temps (show hottest sensor + count)
    let temp_opt = vars.idock_temps.iter().max_by(|a, b| a.1.total_cmp(b.1));
    let has_temp = temp_opt.is_some();
    if let Some((sensor, temp)) = temp_opt {
        sw.temp_orb.value.set_text(&format!("{temp:.0}°"));
        let count = vars.idock_temps.len();
        let temp_tip = if count > 1 {
            format!("Temp {temp:.1} °C · {sensor} ({count} sensors)")
        } else {
            format!("Temp {temp:.1} °C · {sensor}")
        };
        set_orb_tooltip(&sw.temp_orb.container, sw.show_tooltips, &temp_tip);
    }

    relayout_stat_rows(sw, has_disk, has_temp);

    // Net (sum non-loopback rates)
    let mut down_sum = 0u64;
    let mut up_sum = 0u64;
    let mut ifaces = Vec::new();
    for (name, stats) in &vars.idock_net {
        if name == "lo" {
            continue;
        }
        down_sum = down_sum.saturating_add(stats.down);
        up_sum = up_sum.saturating_add(stats.up);
        if stats.down > 0 || stats.up > 0 {
            ifaces.push(name.as_str());
        }
    }
    let down_rate = (down_sum as f64 / interval_secs).round() as u64;
    let up_rate = (up_sum as f64 / interval_secs).round() as u64;
    sw.net_orb.down_lbl.set_text(&format!(
        "↓ {}",
        system_stats::format_rate_compact(down_rate)
    ));
    sw.net_orb
        .up_lbl
        .set_text(&format!("↑ {}", system_stats::format_rate_compact(up_rate)));
    let iface_str = if ifaces.is_empty() {
        "idle".to_string()
    } else {
        ifaces.join(", ")
    };
    let net_tip = format!(
        "↓ {}/s  ↑ {}/s · {iface_str}",
        system_stats::format_bytes_short(down_rate),
        system_stats::format_bytes_short(up_rate)
    );
    set_orb_tooltip(&sw.net_orb.container, sw.show_tooltips, &net_tip);

    // Metadata paths
    sw.cfg_dir_lbl
        .set_text(&format!("idock_config_dir: {}", vars.idock_config_dir));
    sw.cmd_lbl
        .set_text(&format!("idock_cmd: {}", vars.idock_cmd));
    sw.exe_lbl
        .set_text(&format!("idock_executable: {}", vars.idock_executable));
}

fn open_calendar_window(
    app: &Application,
    slot: &Rc<RefCell<Option<glib::WeakRef<ApplicationWindow>>>>,
    target_monitor: Option<&gdk::Monitor>,
    scope_class: &str,
    touch_mode: bool,
    unix_secs: u64,
) {
    let existing = slot.borrow_mut().take();
    if let Some(w) = existing.and_then(|wr| wr.upgrade()) {
        w.close();
    }

    let win = ApplicationWindow::builder()
        .application(app)
        .title("idock Calendar")
        .decorated(false)
        .resizable(false)
        .build();
    win.add_css_class("idock-calendar-window");
    win.add_css_class(scope_class);

    let is_wayland = gdk::Display::default()
        .map(|d| d.backend().is_wayland())
        .unwrap_or(false);
    if is_wayland && gtk4_layer_shell::is_supported() {
        win.init_layer_shell();
        win.set_namespace(Some("idock-calendar"));
        win.set_layer(Layer::Overlay);
        win.set_keyboard_mode(KeyboardMode::OnDemand);
        if let Some(mon) = target_monitor {
            win.set_monitor(Some(mon));
        }
    }

    let card = GtkBox::new(Orientation::Vertical, 10);
    card.add_css_class("idock-calendar-card");

    let header = GtkBox::new(Orientation::Horizontal, 8);
    let title = Label::new(Some("Calendar"));
    title.add_css_class("idock-tray-title");
    title.set_halign(Align::Start);
    title.set_hexpand(true);
    header.append(&title);

    let cal = Calendar::new();
    cal.add_css_class("idock-calendar");
    cal.set_show_heading(true);
    cal.set_show_day_names(true);
    cal.set_show_week_numbers(false);
    if let Ok(dt) = glib::DateTime::from_unix_local(unix_secs as i64) {
        cal.select_day(&dt);
    }

    let today_btn = Button::with_label("Today");
    today_btn.add_css_class("idock-calendar-today-btn");
    today_btn.set_focusable(!touch_mode);
    let cal_today = cal.clone();
    today_btn.connect_clicked(move |_| {
        if let Ok(now) = glib::DateTime::now_local() {
            cal_today.select_day(&now);
        }
    });
    header.append(&today_btn);

    let close_btn = Button::new();
    close_btn.add_css_class("idock-calendar-close-btn");
    close_btn.add_css_class("circular");
    close_btn.set_focusable(!touch_mode);
    close_btn.set_child(Some(&ui::create_vector_icon(14, ui::draw_close_icon)));
    let win_close = win.downgrade();
    close_btn.connect_clicked(move |_| {
        if let Some(w) = win_close.upgrade() {
            w.close();
        }
    });
    header.append(&close_btn);

    card.append(&header);
    card.append(&cal);
    win.set_child(Some(&card));

    let keys = EventControllerKey::new();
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

    let slot_destroy = Rc::clone(slot);
    win.connect_destroy(move |_| {
        if let Ok(mut guard) = slot_destroy.try_borrow_mut() {
            guard.take();
        }
    });

    *slot.borrow_mut() = Some(win.downgrade());
    win.present();
}

struct MenuNav {
    home_view: glib::WeakRef<GtkBox>,
    menu_view: glib::WeakRef<GtkBox>,
    menu_title: glib::WeakRef<Label>,
    menu_list: glib::WeakRef<GtkBox>,
    popover: glib::WeakRef<Popover>,
    manager: TrayManager,
    alive: Rc<Cell<bool>>,
    request_gen: Cell<u64>,
    active_item: RefCell<Option<TrayItem>>,
    stack: RefCell<Vec<(i32, String)>>,
    is_primary_click: Cell<bool>,
}

impl MenuNav {
    fn open_item(self: &Rc<Self>, item: &TrayItem, primary_click: bool) {
        self.stack.borrow_mut().clear();
        self.stack.borrow_mut().push((0, item.display_name()));
        *self.active_item.borrow_mut() = Some(item.clone());
        self.is_primary_click.set(primary_click);
        if let Some(home) = self.home_view.upgrade() {
            home.set_visible(false);
        }
        if let Some(menu) = self.menu_view.upgrade() {
            menu.set_visible(true);
        }
        self.load_current_level();
    }

    fn go_back(self: &Rc<Self>) {
        self.request_gen.set(self.request_gen.get().wrapping_add(1));
        let popped = self.stack.borrow_mut().pop();
        if let (Some((old_id, _)), Some(item)) = (popped, self.active_item.borrow().clone()) {
            self.manager.close_menu_item(&item, old_id);
        }
        if self.stack.borrow().is_empty() {
            *self.active_item.borrow_mut() = None;
            if let Some(menu) = self.menu_view.upgrade() {
                menu.set_visible(false);
            }
            if let Some(home) = self.home_view.upgrade() {
                home.set_visible(true);
            }
        } else {
            self.load_current_level();
        }
    }

    fn close_all(&self) {
        self.request_gen.set(self.request_gen.get().wrapping_add(1));
        let item = self.active_item.borrow_mut().take();
        let levels: Vec<i32> = self
            .stack
            .borrow_mut()
            .drain(..)
            .map(|(id, _)| id)
            .collect();
        if let Some(item) = item {
            for id in levels.into_iter().rev() {
                self.manager.close_menu_item(&item, id);
            }
        }
    }

    fn load_current_level(self: &Rc<Self>) {
        let Some(item) = self.active_item.borrow().clone() else {
            return;
        };
        let Some((parent_id, title)) = self.stack.borrow().last().cloned() else {
            return;
        };

        let gen = self.request_gen.get().wrapping_add(1);
        self.request_gen.set(gen);

        if let Some(lbl) = self.menu_title.upgrade() {
            lbl.set_text(&title);
        }
        if let Some(list) = self.menu_list.upgrade() {
            clear_box(&list);
            let loading = Label::new(Some("Loading…"));
            loading.add_css_class("idock-tray-empty");
            loading.set_halign(Align::Center);
            list.append(&loading);
        }

        let nav_weak = Rc::downgrade(self);
        let item_for_cb = item.clone();
        self.manager
            .fetch_menu_subtree(&item, parent_id, move |entries| {
                let Some(nav) = nav_weak.upgrade() else {
                    return;
                };
                if !nav.alive.get() || nav.request_gen.get() != gen {
                    return;
                }
                if entries.is_empty() && parent_id == 0 {
                    let primary = nav.is_primary_click.get();
                    if let Some(p) = nav.popover.upgrade() {
                        p.popdown();
                    }
                    if primary && !item_for_cb.item_is_menu {
                        nav.manager.activate(&item_for_cb, 0, 0);
                    } else {
                        nav.manager.context_menu(&item_for_cb, 0, 0);
                    }
                    return;
                }
                nav.render_entries(&item_for_cb, entries, gen);
            });
    }

    fn render_entries(self: &Rc<Self>, item: &TrayItem, entries: Vec<TrayMenuEntry>, gen: u64) {
        let Some(list) = self.menu_list.upgrade() else {
            return;
        };
        clear_box(&list);

        if entries.is_empty() {
            let empty = Label::new(Some("No items available"));
            empty.add_css_class("idock-tray-empty");
            empty.set_halign(Align::Center);
            list.append(&empty);
            return;
        }

        let show_toggles = entries.iter().any(|e| e.toggle_type.is_some());
        for entry in entries {
            if entry.is_separator {
                let sep = Separator::new(Orientation::Horizontal);
                sep.add_css_class("idock-tray-sep");
                list.append(&sep);
                continue;
            }

            let row = GtkBox::new(Orientation::Horizontal, 8);
            row.set_hexpand(true);

            if show_toggles {
                let glyph = match (entry.toggle_type.as_deref(), entry.toggle_state) {
                    (Some("checkmark"), 1) => "✓",
                    (Some("checkmark"), -1) => "−",
                    (Some("radio"), 1) => "●",
                    (Some("radio"), 0) => "○",
                    _ => " ",
                };
                let tgl = Label::new(Some(glyph));
                tgl.add_css_class("idock-menu-toggle");
                tgl.set_width_chars(2);
                tgl.set_xalign(0.5);
                row.append(&tgl);
            }

            if let Some(ref icon_name) = entry.icon_name {
                let img = Image::from_icon_name(icon_name);
                img.set_pixel_size(16);
                img.set_valign(Align::Center);
                row.append(&img);
            }

            let lbl = Label::new(Some(&entry.label));
            lbl.set_halign(Align::Start);
            lbl.set_hexpand(true);
            lbl.set_ellipsize(pango::EllipsizeMode::End);
            row.append(&lbl);

            if entry.has_submenu {
                let chev = Label::new(Some("›"));
                chev.add_css_class("idock-tray-chevron");
                row.append(&chev);
            }

            let mbtn = Button::new();
            mbtn.add_css_class("idock-menu-item");
            mbtn.set_focusable(false);
            mbtn.set_child(Some(&row));
            mbtn.set_sensitive(entry.enabled);

            let nav_weak = Rc::downgrade(self);
            let item_ev = item.clone();
            let mid = entry.id;
            let has_submenu = entry.has_submenu;
            let is_checkmark = entry.toggle_type.as_deref() == Some("checkmark");
            let title = entry.label.clone();
            mbtn.connect_clicked(move |_| {
                let Some(nav) = nav_weak.upgrade() else {
                    return;
                };
                if has_submenu {
                    nav.stack.borrow_mut().push((mid, title.clone()));
                    nav.load_current_level();
                } else if is_checkmark {
                    nav.manager.activate_menu_item(&item_ev, mid);
                    let nav_refresh = Rc::downgrade(&nav);
                    glib::timeout_add_local_once(Duration::from_millis(250), move || {
                        if let Some(n) = nav_refresh.upgrade() {
                            if n.alive.get() && n.request_gen.get() == gen {
                                n.load_current_level();
                            }
                        }
                    });
                } else {
                    nav.manager.activate_menu_item(&item_ev, mid);
                    if let Some(p) = nav.popover.upgrade() {
                        p.popdown();
                    }
                }
            });
            list.append(&mbtn);
        }
    }
}

fn clear_box(container: &GtkBox) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

#[allow(clippy::too_many_arguments)]
fn populate_tray_grid(
    tray_grid: &FlowBox,
    tray_empty: &Label,
    tray_count: &Label,
    manager: &TrayManager,
    parent_popover: &glib::WeakRef<Popover>,
    nav: &std::rc::Weak<MenuNav>,
    is_compact: bool,
    show_tooltips: bool,
) {
    while let Some(child) = tray_grid.first_child() {
        tray_grid.remove(&child);
    }

    let items = manager.items();
    tray_count.set_text(&items.len().to_string());

    if items.is_empty() {
        tray_grid.set_visible(false);
        tray_empty.set_visible(true);
        return;
    }

    tray_empty.set_visible(false);
    tray_grid.set_visible(true);
    for item in items {
        let tile = build_tray_bubble(
            &item,
            manager,
            parent_popover,
            nav,
            is_compact,
            show_tooltips,
        );
        let child = gtk4::FlowBoxChild::new();
        child.set_focusable(false);
        child.set_child(Some(&tile));
        tray_grid.append(&child);
    }
}

fn build_tray_bubble(
    item: &TrayItem,
    manager: &TrayManager,
    parent_popover: &glib::WeakRef<Popover>,
    nav: &std::rc::Weak<MenuNav>,
    is_compact: bool,
    show_tooltips: bool,
) -> GtkBox {
    let tile = GtkBox::new(Orientation::Vertical, 4);
    tile.add_css_class("idock-tray-bubble-tile");
    tile.set_halign(Align::Center);
    tile.set_valign(Align::Start);

    let icon_size = if is_compact { 24 } else { 26 };
    let icon_clip = GtkBox::new(Orientation::Horizontal, 0);
    icon_clip.add_css_class("idock-app-icon-clip");
    icon_clip.set_overflow(Overflow::Hidden);
    icon_clip.set_halign(Align::Center);
    icon_clip.set_valign(Align::Center);
    let icon = item.make_icon_image(icon_size);
    icon.set_halign(Align::Center);
    icon.set_valign(Align::Center);
    icon_clip.append(&icon);

    let btn = Button::new();
    btn.add_css_class("idock-tray-bubble");
    btn.add_css_class("circular");
    if item.needs_attention() {
        btn.add_css_class("has-attention");
    }
    btn.set_halign(Align::Center);
    btn.set_valign(Align::Center);
    btn.set_focusable(false);
    btn.set_child(Some(&icon_clip));
    if show_tooltips {
        btn.set_tooltip_text(Some(&item.display_name()));
    } else {
        btn.set_has_tooltip(false);
    }

    // Left-click opens the tray menu directly (or falls back to Activate if no menu exists),
    // matching how users expect menu-driven trays like nm-applet and blueman to respond.
    let mgr_click = manager.clone();
    let item_click = item.clone();
    let pop_weak = parent_popover.clone();
    let nav_click = nav.clone();
    btn.connect_clicked(move |_| {
        if item_click.has_menu() {
            if let Some(n) = nav_click.upgrade() {
                n.open_item(&item_click, true);
            }
        } else {
            mgr_click.activate(&item_click, 0, 0);
            if let Some(p) = pop_weak.upgrade() {
                p.popdown();
            }
        }
    });

    let right_click = GestureClick::builder().button(3).build();
    let mgr_menu = manager.clone();
    let item_menu = item.clone();
    let pop_rc = parent_popover.clone();
    let nav_rc = nav.clone();
    right_click.connect_pressed(move |_, _, _, _| {
        if item_menu.has_menu() {
            if let Some(n) = nav_rc.upgrade() {
                n.open_item(&item_menu, false);
            }
        } else {
            mgr_menu.context_menu(&item_menu, 0, 0);
            if let Some(p) = pop_rc.upgrade() {
                p.popdown();
            }
        }
    });
    btn.add_controller(right_click);

    let caption = Label::new(Some(&item.display_name()));
    caption.add_css_class("idock-tray-bubble-label");
    caption.set_halign(Align::Center);
    caption.set_justify(gtk4::Justification::Center);
    caption.set_max_width_chars(8);
    caption.set_lines(1);
    caption.set_ellipsize(pango::EllipsizeMode::End);

    tile.append(&btn);
    tile.append(&caption);
    tile
}
