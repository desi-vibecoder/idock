use crate::config::Config;
use crate::system_stats::{self, MagicVars, StatsCollector};
use crate::tray::{TrayItem, TrayManager};
use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{
    pango, Align, Box as GtkBox, Button, GestureClick, Label, Orientation, PolicyType, Popover,
    PositionType, ProgressBar, ScrolledWindow, Separator,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Default)]
pub struct TrayPopup {
    popover: Rc<RefCell<Option<glib::WeakRef<Popover>>>>,
}

impl TrayPopup {
    pub fn close(&self) {
        let existing = self.popover.borrow_mut().take();
        if let Some(p) = existing.and_then(|w| w.upgrade()) {
            p.popdown();
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn toggle<FOpen, FClose>(
        &self,
        anchor: &Button,
        config: &Config,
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

        let popover = Popover::new();
        popover.add_css_class("idock-popover");
        popover.add_css_class("idock-tray-popover");
        popover.add_css_class(scope_class);
        popover.set_has_arrow(true);
        popover.set_position(PositionType::Top);
        popover.set_parent(anchor);
        popover.set_autohide(true);

        let root = GtkBox::new(Orientation::Vertical, 8);
        root.add_css_class("idock-tray-root");
        root.set_size_request(popover_width, -1);

        // Header: title + live clock + battery/AC badge
        let header = GtkBox::new(Orientation::Horizontal, 8);
        header.add_css_class("idock-tray-header");
        let title = Label::new(Some("System & Tray"));
        title.add_css_class("idock-tray-title");
        title.set_halign(Align::Start);
        title.set_hexpand(true);
        header.append(&title);

        let clock_label = Label::new(Some(&system_stats::format_clock_hms(
            system_stats::current_unix_time(),
        )));
        clock_label.add_css_class("idock-tray-clock");
        header.append(&clock_label);

        let bat_badge = Label::new(None);
        bat_badge.add_css_class("idock-tray-badge");
        bat_badge.set_visible(false);
        header.append(&bat_badge);
        root.append(&header);

        let stats_widgets = if config.stats_enabled {
            let cards = GtkBox::new(Orientation::Vertical, 6);
            cards.add_css_class("idock-stack-list");

            let cpu_card = make_stat_card("CPU");
            cards.append(&cpu_card.container);

            let ram_card = make_stat_card("RAM");
            cards.append(&ram_card.container);

            let disk_card = make_stat_card("Disk");
            cards.append(&disk_card.container);

            let temp_card = make_stat_card("Temp");
            temp_card.bar.set_visible(false);
            temp_card.container.set_visible(false);
            cards.append(&temp_card.container);

            let net_card = make_stat_card("Net");
            net_card.bar.set_visible(false);
            cards.append(&net_card.container);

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

            root.append(&cards);
            root.append(&meta_toggle);
            root.append(&meta_box);

            Some(StatsWidgets {
                bat_badge,
                cpu_card,
                ram_card,
                disk_card,
                temp_card,
                net_card,
                cfg_dir_lbl,
                cmd_lbl,
                exe_lbl,
            })
        } else {
            None
        };

        // Background Apps (StatusNotifierItem system tray) stack section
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

            let tray_list = GtkBox::new(Orientation::Vertical, 4);
            tray_list.add_css_class("idock-tray-apps-list");

            let tray_scroll = ScrolledWindow::builder()
                .hscrollbar_policy(PolicyType::Never)
                .vscrollbar_policy(PolicyType::Automatic)
                .propagate_natural_height(true)
                .max_content_height(180)
                .has_frame(false)
                .child(&tray_list)
                .build();
            tray_scroll.add_css_class("idock-tray-scroll");
            root.append(&tray_scroll);

            Some((tray_list, tray_count))
        } else {
            None
        };

        popover.set_child(Some(&root));

        let alive = Rc::new(Cell::new(true));
        let stats_interval_secs = (config.stats_interval_ms as f64 / 1000.0).max(0.25);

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

        // Lightweight 1s clock update matching Eww's EWW_TIME cadence.
        let alive_time = Rc::clone(&alive);
        let collector_time = Rc::clone(&stats_collector);
        let clock_ref = clock_label.clone();
        glib::timeout_add_local(Duration::from_millis(config.time_interval_ms), move || {
            if !alive_time.get() {
                return glib::ControlFlow::Break;
            }
            let unix = collector_time.borrow_mut().collect_time_only();
            clock_ref.set_text(&system_stats::format_clock_hms(unix));
            glib::ControlFlow::Continue
        });

        if let Some((tray_list, tray_count)) = tray_section {
            let scope_owned = scope_class.to_string();
            let rebuild_tray = {
                let tray_list = tray_list.clone();
                let tray_count = tray_count.clone();
                let mgr = tray_manager.clone();
                let parent_pop = popover.downgrade();
                let alive_check = Rc::clone(&alive);
                move || {
                    if !alive_check.get() {
                        return;
                    }
                    populate_tray_list(&tray_list, &tray_count, &mgr, &parent_pop, &scope_owned);
                }
            };
            rebuild_tray();
            tray_manager.add_listener(rebuild_tray);
        }

        let slot = Rc::clone(&self.popover);
        let alive_close = Rc::clone(&alive);
        popover.connect_closed(move |p| {
            alive_close.set(false);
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
struct StatCard {
    container: GtkBox,
    value: Label,
    detail: Label,
    bar: ProgressBar,
}

#[derive(Clone)]
struct StatsWidgets {
    bat_badge: Label,
    cpu_card: StatCard,
    ram_card: StatCard,
    disk_card: StatCard,
    temp_card: StatCard,
    net_card: StatCard,
    cfg_dir_lbl: Label,
    cmd_lbl: Label,
    exe_lbl: Label,
}

fn make_stat_card(name: &str) -> StatCard {
    let container = GtkBox::new(Orientation::Vertical, 3);
    container.add_css_class("idock-stack-card");

    let top = GtkBox::new(Orientation::Horizontal, 6);
    let label = Label::new(Some(name));
    label.add_css_class("idock-stack-label");
    label.set_halign(Align::Start);
    label.set_hexpand(true);

    let value = Label::new(Some("—"));
    value.add_css_class("idock-stack-value");
    value.set_halign(Align::End);
    top.append(&label);
    top.append(&value);

    let detail = Label::new(None);
    detail.add_css_class("idock-stack-detail");
    detail.set_halign(Align::Start);
    detail.set_ellipsize(pango::EllipsizeMode::End);

    let bar = ProgressBar::new();
    bar.add_css_class("idock-stack-bar");

    container.append(&top);
    container.append(&bar);
    container.append(&detail);

    StatCard {
        container,
        value,
        detail,
        bar,
    }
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
    sw.cpu_card
        .value
        .set_text(&format!("{:.1}%", vars.idock_cpu.avg));
    sw.cpu_card
        .bar
        .set_fraction((vars.idock_cpu.avg / 100.0).clamp(0.0, 1.0));
    let freq_part = if avg_freq > 0 {
        format!("{core_count} cores · {avg_freq} MHz")
    } else {
        format!("{core_count} cores")
    };
    sw.cpu_card.detail.set_text(&freq_part);

    // RAM
    sw.ram_card
        .value
        .set_text(&format!("{:.1}%", vars.idock_ram.used_mem_perc));
    sw.ram_card
        .bar
        .set_fraction((vars.idock_ram.used_mem_perc / 100.0).clamp(0.0, 1.0));
    let mut ram_detail = format!(
        "{} / {}",
        system_stats::format_bytes_short(vars.idock_ram.used_mem),
        system_stats::format_bytes_short(vars.idock_ram.total_mem)
    );
    if vars.idock_ram.total_swap > 0 {
        let swap_used = vars
            .idock_ram
            .total_swap
            .saturating_sub(vars.idock_ram.free_swap);
        ram_detail.push_str(&format!(
            " · swap {}",
            system_stats::format_bytes_short(swap_used)
        ));
    }
    sw.ram_card.detail.set_text(&ram_detail);

    // Disk (prefer "/", otherwise first mount)
    if let Some((mount, disk)) = vars
        .idock_disk
        .get_key_value("/")
        .or_else(|| vars.idock_disk.iter().next())
    {
        sw.disk_card.container.set_visible(true);
        sw.disk_card
            .value
            .set_text(&format!("{:.1}%", disk.used_perc));
        sw.disk_card
            .bar
            .set_fraction((disk.used_perc / 100.0).clamp(0.0, 1.0));
        let extra = vars.idock_disk.len().saturating_sub(1);
        let extra_suffix = if extra > 0 {
            format!(" (+{extra} more)")
        } else {
            String::new()
        };
        sw.disk_card.detail.set_text(&format!(
            "{mount} · {} / {}{extra_suffix}",
            system_stats::format_bytes_short(disk.used),
            system_stats::format_bytes_short(disk.total)
        ));
    } else {
        sw.disk_card.container.set_visible(false);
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
    if let Some((sensor, temp)) = vars.idock_temps.iter().max_by(|a, b| a.1.total_cmp(b.1)) {
        sw.temp_card.container.set_visible(true);
        sw.temp_card.value.set_text(&format!("{temp:.1} °C"));
        let count = vars.idock_temps.len();
        sw.temp_card.detail.set_text(&if count > 1 {
            format!("{sensor} ({count} sensors)")
        } else {
            sensor.clone()
        });
    } else {
        sw.temp_card.container.set_visible(false);
    }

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
    sw.net_card.value.set_text(&format!(
        "↓ {}/s  ↑ {}/s",
        system_stats::format_bytes_short(down_rate),
        system_stats::format_bytes_short(up_rate)
    ));
    sw.net_card.detail.set_text(&if ifaces.is_empty() {
        "idle".to_string()
    } else {
        ifaces.join(", ")
    });

    // Metadata paths
    sw.cfg_dir_lbl
        .set_text(&format!("idock_config_dir: {}", vars.idock_config_dir));
    sw.cmd_lbl
        .set_text(&format!("idock_cmd: {}", vars.idock_cmd));
    sw.exe_lbl
        .set_text(&format!("idock_executable: {}", vars.idock_executable));
}

fn populate_tray_list(
    tray_list: &GtkBox,
    tray_count: &Label,
    manager: &TrayManager,
    parent_popover: &glib::WeakRef<Popover>,
    scope_class: &str,
) {
    while let Some(child) = tray_list.first_child() {
        tray_list.remove(&child);
    }

    let items = manager.items();
    tray_count.set_text(&items.len().to_string());

    if items.is_empty() {
        let empty = Label::new(Some("No background tray apps"));
        empty.add_css_class("idock-tray-empty");
        empty.set_halign(Align::Center);
        tray_list.append(&empty);
        return;
    }

    for item in items {
        let row_btn = build_tray_row(&item, manager, parent_popover, scope_class);
        tray_list.append(&row_btn);
    }
}

fn build_tray_row(
    item: &TrayItem,
    manager: &TrayManager,
    parent_popover: &glib::WeakRef<Popover>,
    scope_class: &str,
) -> Button {
    let row = GtkBox::new(Orientation::Horizontal, 10);
    row.set_hexpand(true);

    let icon = item.make_icon_image(20);
    icon.set_valign(Align::Center);
    row.append(&icon);

    let name = Label::new(Some(&item.display_name()));
    name.add_css_class("idock-tray-row-label");
    name.set_halign(Align::Start);
    name.set_hexpand(true);
    name.set_ellipsize(pango::EllipsizeMode::End);
    row.append(&name);

    if item.needs_attention() {
        let dot = GtkBox::new(Orientation::Horizontal, 0);
        dot.add_css_class("idock-dot");
        dot.add_css_class("urgent");
        dot.set_valign(Align::Center);
        row.append(&dot);
    }

    if item.menu_path.is_some() {
        let chev = Label::new(Some("›"));
        chev.add_css_class("idock-tray-chevron");
        row.append(&chev);
    }

    let btn = Button::new();
    btn.add_css_class("idock-tray-row");
    btn.set_focusable(false);
    btn.set_child(Some(&row));

    let mgr_click = manager.clone();
    let item_click = item.clone();
    let pop_weak = parent_popover.clone();
    let scope_click = scope_class.to_string();
    let btn_weak = btn.downgrade();
    btn.connect_clicked(move |_| {
        if item_click.item_is_menu && item_click.menu_path.is_some() {
            if let Some(anchor) = btn_weak.upgrade() {
                open_tray_item_menu(&anchor, &item_click, &mgr_click, &scope_click);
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
    let scope_menu = scope_class.to_string();
    let btn_weak_rc = btn.downgrade();
    right_click.connect_pressed(move |_, _, _, _| {
        if let Some(anchor) = btn_weak_rc.upgrade() {
            open_tray_item_menu(&anchor, &item_menu, &mgr_menu, &scope_menu);
        }
    });
    btn.add_controller(right_click);

    btn
}

fn open_tray_item_menu(anchor: &Button, item: &TrayItem, manager: &TrayManager, scope_class: &str) {
    let anchor_weak = anchor.downgrade();
    let mgr = manager.clone();
    let item_owned = item.clone();
    let scope_owned = scope_class.to_string();
    manager.fetch_menu(item, move |entries| {
        let Some(anchor_btn) = anchor_weak.upgrade() else {
            return;
        };
        if entries.is_empty() {
            mgr.context_menu(&item_owned, 0, 0);
            return;
        }
        let menu_pop = Popover::new();
        menu_pop.add_css_class("idock-popover");
        menu_pop.add_css_class(&scope_owned);
        menu_pop.set_has_arrow(true);
        menu_pop.set_position(PositionType::Right);
        menu_pop.set_parent(&anchor_btn);
        menu_pop.set_autohide(true);

        let list = GtkBox::new(Orientation::Vertical, 2);
        for entry in entries {
            if entry.is_separator {
                list.append(&Separator::new(Orientation::Horizontal));
                continue;
            }
            let lbl = Label::new(Some(&entry.label));
            lbl.set_halign(Align::Start);
            let mbtn = Button::new();
            mbtn.add_css_class("idock-menu-item");
            mbtn.set_child(Some(&lbl));
            mbtn.set_sensitive(entry.enabled);
            let mgr_ev = mgr.clone();
            let item_ev = item_owned.clone();
            let pop_ref = menu_pop.clone();
            let mid = entry.id;
            mbtn.connect_clicked(move |_| {
                mgr_ev.activate_menu_item(&item_ev, mid);
                pop_ref.popdown();
            });
            list.append(&mbtn);
        }

        menu_pop.set_child(Some(&list));
        menu_pop.connect_closed(|p| {
            p.unparent();
        });
        menu_pop.popup();
    });
}
