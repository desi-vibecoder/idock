use crate::config::{Config, ThemeMode};

/// Resolved pixel dimensions after applying responsive screen-width fitting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectiveLayout {
    pub icon_size: i32,
    pub padding_x: i32,
    pub padding_y: i32,
    pub item_spacing: i32,
    pub outer_padding_x: i32,
    pub btn_padding: i32,
    pub sep_margin_x: i32,
    pub corner_radius: i32,
    pub app_btn_content: i32,
    pub action_btn_size: i32,
    pub action_icon_size: i32,
    pub trigger_width: i32,
    pub handle_width: i32,
    pub handle_height: i32,
    pub apps_min_width: i32,
    pub apps_max_width: i32,
    pub apps_min_height: i32,
    pub is_compact: bool,
}

impl EffectiveLayout {
    pub fn app_btn_outer(&self) -> i32 {
        self.app_btn_content + self.btn_padding * 2
    }

    pub fn action_btn_outer(&self) -> i32 {
        // 1px border on left and right
        self.action_btn_size + 2
    }

    pub fn chrome_width(&self) -> i32 {
        // outer padding (L+R) + pill padding (L+R) + pill 1px border (L+R)
        self.outer_padding_x * 2 + self.padding_x * 2 + 2
    }

    pub fn sep_width(&self, has_sep: bool) -> i32 {
        if has_sep {
            // 1px separator + horizontal margins + pill spacing on both sides
            1 + self.sep_margin_x * 2 + self.item_spacing * 2
        } else {
            0
        }
    }

    pub fn actions_width(&self, action_count: i32) -> i32 {
        if action_count <= 0 {
            return 0;
        }
        let gap = self.item_spacing.max(4);
        let margin_left = if self.is_compact { 0 } else { 2 };
        margin_left + action_count * self.action_btn_outer() + (action_count - 1) * gap
    }

    pub fn apps_natural_width(&self, app_count: usize) -> i32 {
        if app_count == 0 {
            0
        } else {
            let n = app_count as i32;
            n * self.app_btn_outer() + (n - 1) * self.item_spacing
        }
    }

    pub fn estimated_total_width(&self, app_count: usize, action_count: i32, has_sep: bool) -> i32 {
        self.chrome_width()
            + self.apps_natural_width(app_count)
            + self.sep_width(has_sep)
            + self.actions_width(action_count)
    }
}

/// Computes effective layout dimensions that respect `config.max_width` and `available_width`.
/// On narrow displays (such as phones like iPhone 7 at 375px logical width), chrome and icon
/// sizes tighten automatically and `apps_max_width` caps the scrollable apps strip so the dock
/// never overflows the screen edge.
pub fn compute_layout(
    config: &Config,
    available_width: Option<i32>,
    app_count: usize,
) -> EffectiveLayout {
    let max_width = match (config.fit_to_screen, available_width, config.max_width) {
        (true, Some(avail), Some(cfg_max)) => Some(avail.min(cfg_max).max(160)),
        (true, Some(avail), None) => Some(avail.max(160)),
        (_, _, Some(cfg_max)) => Some(cfg_max.max(160)),
        (_, _, None) => None,
    };

    let action_count = i32::from(config.show_app_drawer)
        + i32::from(config.show_tray_button)
        + i32::from(config.show_back_button)
        + i32::from(config.show_close_button);
    let has_sep = action_count > 0 && (app_count > 0 || config.show_unpinned_running);

    let mut icon_size = config.icon_size;
    let mut padding_x = config.padding_x;
    let mut padding_y = config.padding_y;
    let mut item_spacing = config.item_spacing;
    let mut outer_padding_x = config.outer_padding_x;
    let mut btn_padding = if icon_size <= 36 { 3 } else { 4 };
    let mut sep_margin_x = if icon_size <= 36 { 3 } else { 4 };
    let mut touch_target = if config.touch_mode {
        config.touch_min_target
    } else {
        0
    };
    let mut corner_radius = config.corner_radius;
    let mut is_compact = false;

    let build_candidate = |icon_size: i32,
                           padding_x: i32,
                           padding_y: i32,
                           item_spacing: i32,
                           outer_padding_x: i32,
                           btn_padding: i32,
                           sep_margin_x: i32,
                           touch_target: i32,
                           corner_radius: i32,
                           is_compact: bool|
     -> EffectiveLayout {
        let app_min_from_touch = (touch_target - btn_padding * 2).max(icon_size);
        let app_btn_content = if touch_target > 0 {
            app_min_from_touch
        } else {
            icon_size
        };
        let base_action = (icon_size - 4).clamp(28, 56);
        let action_btn_size = if touch_target > 0 {
            base_action.max(touch_target)
        } else {
            base_action
        };
        let action_icon_size = (icon_size / 2).clamp(14, 28);
        let trigger_cap = max_width
            .map(|mw| (mw - outer_padding_x * 2).max(64))
            .unwrap_or(config.auto_hide_trigger_width);
        let trigger_width = config.auto_hide_trigger_width.min(trigger_cap);
        let handle_width = (trigger_width / 2).clamp(48, 180);
        let handle_height = (config.auto_hide_trigger_height / 2).clamp(4, 6);

        let dot_extra = if config.show_running_dots { 8 } else { 0 };
        let app_btn_outer = app_btn_content + btn_padding * 2;
        EffectiveLayout {
            icon_size,
            padding_x,
            padding_y,
            item_spacing,
            outer_padding_x,
            btn_padding,
            sep_margin_x,
            corner_radius,
            app_btn_content,
            action_btn_size,
            action_icon_size,
            trigger_width,
            handle_width,
            handle_height,
            apps_min_width: 0,
            apps_max_width: 4096,
            apps_min_height: app_btn_outer + dot_extra,
            is_compact,
        }
    };

    let mut layout = build_candidate(
        icon_size,
        padding_x,
        padding_y,
        item_spacing,
        outer_padding_x,
        btn_padding,
        sep_margin_x,
        touch_target,
        corner_radius,
        is_compact,
    );

    if let Some(max_w) = max_width {
        if layout.estimated_total_width(app_count, action_count, has_sep) > max_w {
            is_compact = true;
            outer_padding_x = outer_padding_x.min(6);
            padding_x = padding_x.min(8);
            padding_y = padding_y.min(7);
            item_spacing = item_spacing.min(4);
            btn_padding = btn_padding.min(2);
            sep_margin_x = sep_margin_x.min(2);
            corner_radius = corner_radius.min(20);
            layout = build_candidate(
                icon_size,
                padding_x,
                padding_y,
                item_spacing,
                outer_padding_x,
                btn_padding,
                sep_margin_x,
                touch_target,
                corner_radius,
                is_compact,
            );
        }

        if layout.estimated_total_width(app_count, action_count, has_sep) > max_w {
            outer_padding_x = outer_padding_x.min(4);
            padding_x = padding_x.min(6);
            padding_y = padding_y.min(6);
            item_spacing = item_spacing.min(3);
            btn_padding = 2;
            sep_margin_x = 1;
            corner_radius = corner_radius.min(18);
            layout = build_candidate(
                icon_size,
                padding_x,
                padding_y,
                item_spacing,
                outer_padding_x,
                btn_padding,
                sep_margin_x,
                touch_target,
                corner_radius,
                is_compact,
            );
        }

        // Progressively scale icons (and touch targets down to a phone-usable floor) until it fits.
        while layout.estimated_total_width(app_count, action_count, has_sep) > max_w
            && (icon_size > 24 || touch_target > 30)
        {
            if icon_size > 24 {
                icon_size = (icon_size - 2).max(24);
            }
            if touch_target > 30 {
                touch_target = (touch_target - 2).max(30);
            }
            layout = build_candidate(
                icon_size,
                padding_x,
                padding_y,
                item_spacing,
                outer_padding_x,
                btn_padding,
                sep_margin_x,
                touch_target,
                corner_radius,
                is_compact,
            );
        }

        // Cap the scrollable app strip so even 10+ pinned apps on a 250px screen never overflow.
        let fixed =
            layout.chrome_width() + layout.sep_width(has_sep) + layout.actions_width(action_count);
        layout.apps_max_width = (max_w - fixed).max(layout.app_btn_outer());
        layout.apps_min_width = layout
            .apps_natural_width(app_count)
            .min(layout.apps_max_width);
    } else {
        let natural = layout.apps_natural_width(app_count);
        layout.apps_min_width = natural;
        layout.apps_max_width = natural.max(layout.app_btn_outer());
    }

    layout
}

pub fn resolve_is_dark(config: &Config, prefer_dark: bool) -> bool {
    match config.theme {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::Auto => {
            if let Ok(Some(bg)) = config.parsed_bg_color() {
                bg.luminance() < 0.52
            } else {
                prefer_dark
            }
        }
    }
}

pub fn generate_css(
    config: &Config,
    is_dark: bool,
    layout: &EffectiveLayout,
    scope: &str,
) -> String {
    let opacity = config.opacity.clamp(0.1, 1.0);
    let custom_bg = config.parsed_bg_color().ok().flatten();
    let (pill_top, pill_bottom) = if let Some(bg) = custom_bg {
        let base_alpha = bg.a.unwrap_or(opacity).clamp(0.05, 1.0);
        let top_alpha = (base_alpha + 0.06).min(0.99);
        let bottom_alpha = (base_alpha - 0.04).max(0.05);
        (
            bg.to_css_rgba_shifted(0.10, top_alpha),
            bg.to_css_rgba_shifted(-0.08, bottom_alpha),
        )
    } else {
        let top_opacity = (opacity + 0.08).min(0.98);
        let bottom_opacity = (opacity - 0.04).max(0.08);
        if is_dark {
            (
                format!("rgba(44, 44, 52, {top_opacity:.2})"),
                format!("rgba(24, 24, 30, {bottom_opacity:.2})"),
            )
        } else {
            (
                format!("rgba(252, 252, 255, {top_opacity:.2})"),
                format!("rgba(232, 234, 242, {bottom_opacity:.2})"),
            )
        }
    };

    let dur = config.animation_duration_ms;
    let menu_min_height = if config.touch_mode { 40 } else { 28 };
    let hover_transform = if layout.is_compact {
        "translateY(-2px) scale(1.06)"
    } else {
        "translateY(-4px) scale(1.12)"
    };
    let outer_top = if layout.is_compact { 10 } else { 16 };
    let actions_margin_left = if layout.is_compact { 0 } else { 2 };
    let actions_margin_bottom = if layout.is_compact { 4 } else { 6 };

    let action_radius = layout.action_btn_outer() / 2;
    let app_btn_radius = layout.app_btn_outer() / 2;
    let drawer_close_radius = 23; // (44px min-size + 2 * 1px border) / 2
    let bounce_high = if layout.is_compact { 7 } else { 10 };
    let bounce_low = if layout.is_compact { 3 } else { 5 };
    let bounce_room = bounce_high + 2;

    let palette = if is_dark {
        Palette {
            pill_border: "rgba(255, 255, 255, 0.16)",
            pill_inset: "rgba(255, 255, 255, 0.14)",
            pill_shadow: "rgba(0, 0, 0, 0.44)",
            divider: "rgba(255, 255, 255, 0.18)",
            item_hover: "rgba(255, 255, 255, 0.16)",
            dot_running: "rgba(255, 255, 255, 0.62)",
            dot_focused: "rgba(255, 255, 255, 0.96)",
            dot_urgent: "#ff9f0a",
            action_bg: "rgba(255, 255, 255, 0.12)",
            action_border: "rgba(255, 255, 255, 0.16)",
            action_fg: "rgba(255, 255, 255, 0.92)",
            destructive_hover_bg: "rgba(255, 69, 58, 0.88)",
            close_hover_fg: "#ffffff",
            disabled_fg: "rgba(255, 255, 255, 0.30)",
            popover_bg: "rgba(32, 32, 38, 0.96)",
            popover_border: "rgba(255, 255, 255, 0.15)",
            popover_fg: "#f5f5f7",
            handle_bg: "rgba(255, 255, 255, 0.52)",
            handle_border: "rgba(0, 0, 0, 0.26)",
        }
    } else {
        Palette {
            pill_border: "rgba(255, 255, 255, 0.72)",
            pill_inset: "rgba(255, 255, 255, 0.85)",
            pill_shadow: "rgba(0, 0, 0, 0.20)",
            divider: "rgba(18, 22, 32, 0.16)",
            item_hover: "rgba(18, 22, 32, 0.10)",
            dot_running: "rgba(24, 28, 38, 0.48)",
            dot_focused: "rgba(24, 28, 38, 0.92)",
            dot_urgent: "#ff9500",
            action_bg: "rgba(255, 255, 255, 0.56)",
            action_border: "rgba(18, 22, 32, 0.10)",
            action_fg: "rgba(24, 28, 38, 0.88)",
            destructive_hover_bg: "rgba(255, 59, 48, 0.90)",
            close_hover_fg: "#ffffff",
            disabled_fg: "rgba(24, 28, 38, 0.30)",
            popover_bg: "rgba(250, 250, 252, 0.96)",
            popover_border: "rgba(18, 22, 32, 0.12)",
            popover_fg: "#1c1c1e",
            handle_bg: "rgba(24, 28, 38, 0.42)",
            handle_border: "rgba(255, 255, 255, 0.60)",
        }
    };

    let drawer_search_bg = if is_dark {
        "rgba(255, 255, 255, 0.11)"
    } else {
        "rgba(255, 255, 255, 0.72)"
    };

    let launch_bounce_css = if dur > 0 {
        format!(
            r#"
@keyframes idock-bounce-{scope} {{
    0%   {{ transform: translateY(0px); }}
    18%  {{ transform: translateY(-{bounce_high}px); }}
    36%  {{ transform: translateY(0px); }}
    52%  {{ transform: translateY(-{bounce_low}px); }}
    68%  {{ transform: translateY(0px); }}
    100% {{ transform: translateY(0px); }}
}}

.{scope} button.idock-app-btn.launching .idock-app-icon {{
    animation-name: idock-bounce-{scope};
    animation-duration: 950ms;
    animation-timing-function: cubic-bezier(0.28, 0.84, 0.42, 1);
    animation-iteration-count: infinite;
}}
"#,
            scope = scope,
            bounce_high = bounce_high,
            bounce_low = bounce_low,
        )
    } else {
        String::new()
    };

    let interaction_css = if config.touch_mode {
        format!(
            r#"
.{scope} button.idock-app-btn:hover,
.{scope} button.idock-app-btn:active,
.{scope} button.idock-app-btn:focus,
.{scope} button.idock-app-btn:focus-visible,
.{scope} button.idock-app-btn.focused {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    outline-width: 0;
    transform: none;
}}

.{scope} button.idock-action-btn:hover,
.{scope} button.idock-action-btn:active,
.{scope} button.idock-action-btn:focus,
.{scope} button.idock-action-btn:focus-visible {{
    background-color: {action_bg};
    background-image: none;
    border-color: {action_border};
    color: {action_fg};
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.10);
    outline: none;
    outline-width: 0;
    transform: none;
}}

.{scope} button.idock-close-btn.no-window:hover,
.{scope} button.idock-close-btn.no-window:active,
.{scope} button.idock-close-btn.no-window:focus,
.{scope} button.idock-close-btn.no-window:focus-visible {{
    background-color: {action_bg};
    background-image: none;
    border-color: {action_border};
    color: {disabled_fg};
    opacity: 0.72;
    outline: none;
    outline-width: 0;
    transform: none;
}}

.{scope} button.idock-drawer-close-btn:hover,
.{scope} button.idock-drawer-close-btn:active,
.{scope} button.idock-drawer-close-btn:focus,
.{scope} button.idock-drawer-close-btn:focus-visible {{
    background-color: {drawer_search_bg};
    background-image: none;
    border-color: {popover_border};
    color: {popover_fg};
    box-shadow: none;
    outline: none;
    outline-width: 0;
    transform: none;
}}

.{scope} button.idock-drawer-tile:hover,
.{scope} button.idock-drawer-tile:active,
.{scope} button.idock-drawer-tile:focus,
.{scope} button.idock-drawer-tile:focus-visible {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    outline-width: 0;
    transform: none;
}}
"#,
            scope = scope,
            action_bg = palette.action_bg,
            action_border = palette.action_border,
            action_fg = palette.action_fg,
            disabled_fg = palette.disabled_fg,
            drawer_search_bg = drawer_search_bg,
            popover_border = palette.popover_border,
            popover_fg = palette.popover_fg,
        )
    } else {
        format!(
            r#"
.{scope} button.idock-app-btn:hover {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    outline-width: 0;
    transform: {hover_transform};
}}

.{scope} button.idock-app-btn:active {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    outline-width: 0;
    transform: translateY(-1px) scale(0.92);
}}

.{scope} button.idock-app-btn:focus,
.{scope} button.idock-app-btn:focus-visible,
.{scope} button.idock-app-btn.focused {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    outline-width: 0;
}}

.{scope} button.idock-action-btn:hover {{
    background-color: {action_bg};
    background-image: none;
    border-color: {action_border};
    color: {action_fg};
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.10);
    outline: none;
    outline-width: 0;
    transform: translateY(-2px) scale(1.07);
}}

.{scope} button.idock-action-btn:active {{
    background-color: {action_bg};
    background-image: none;
    border-color: {action_border};
    color: {action_fg};
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.10);
    outline: none;
    outline-width: 0;
    transform: scale(0.91);
}}

.{scope} button.idock-action-btn:focus,
.{scope} button.idock-action-btn:focus-visible {{
    background-color: {action_bg};
    background-image: none;
    border-color: {action_border};
    color: {action_fg};
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.10);
    outline: none;
    outline-width: 0;
}}

.{scope} button.idock-close-btn.no-window:hover,
.{scope} button.idock-close-btn.no-window:active,
.{scope} button.idock-close-btn.no-window:focus,
.{scope} button.idock-close-btn.no-window:focus-visible {{
    background-color: {action_bg};
    background-image: none;
    border-color: {action_border};
    color: {disabled_fg};
    opacity: 0.72;
    outline: none;
    outline-width: 0;
}}

.{scope} button.idock-drawer-close-btn:hover {{
    background-color: {drawer_search_bg};
    background-image: none;
    border-color: {popover_border};
    color: {popover_fg};
    box-shadow: none;
    outline: none;
    outline-width: 0;
    transform: scale(1.07);
}}

.{scope} button.idock-drawer-close-btn:active {{
    background-color: {drawer_search_bg};
    background-image: none;
    border-color: {popover_border};
    color: {popover_fg};
    box-shadow: none;
    outline: none;
    outline-width: 0;
    transform: scale(0.91);
}}

.{scope} button.idock-drawer-close-btn:focus,
.{scope} button.idock-drawer-close-btn:focus-visible {{
    background-color: {drawer_search_bg};
    background-image: none;
    border-color: {popover_border};
    color: {popover_fg};
    box-shadow: none;
    outline: none;
    outline-width: 0;
}}

.{scope} button.idock-drawer-tile:hover {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    outline-width: 0;
    transform: scale(1.06);
}}

.{scope} button.idock-drawer-tile:active {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    outline-width: 0;
    transform: scale(0.95);
}}

.{scope} button.idock-drawer-tile:focus,
.{scope} button.idock-drawer-tile:focus-visible {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    outline-width: 0;
}}
"#,
            scope = scope,
            hover_transform = hover_transform,
            action_bg = palette.action_bg,
            action_border = palette.action_border,
            action_fg = palette.action_fg,
            disabled_fg = palette.disabled_fg,
            drawer_search_bg = drawer_search_bg,
            popover_border = palette.popover_border,
            popover_fg = palette.popover_fg,
        )
    };

    format!(
        r#"
window.idock-window.{scope},
window.idock-window.background.{scope},
window.idock-window.csd.{scope} {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    box-shadow: none;
    border: none;
    outline: none;
    margin: 0;
    padding: 0;
}}

window.idock-window.{scope} decoration,
window.idock-window.{scope} revealer,
.{scope} .idock-root,
.{scope} .idock-outer {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    box-shadow: none;
    border: none;
    outline: none;
}}

.{scope} .idock-outer {{
    padding: {outer_top}px {outer_px}px {margin_bottom}px {outer_px}px;
}}

.{scope} .idock-pill {{
    background-color: transparent;
    background-image: linear-gradient(180deg, {pill_top}, {pill_bottom});
    background-clip: padding-box;
    border-radius: {radius}px;
    border: 1px solid {pill_border};
    box-shadow:
        inset 0 1px 0 0 {pill_inset},
        0 12px 30px -6px {pill_shadow},
        0 2px 8px -2px {pill_shadow};
    padding: {py}px {px}px;
}}

.{scope} scrolledwindow.idock-apps-scroll {{
    background: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    margin-top: -{bounce_room}px;
}}

.{scope} scrolledwindow.idock-apps-scroll > viewport {{
    background: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
}}

.{scope} .idock-apps-inner {{
    padding-top: {bounce_room}px;
    background: transparent;
    background-image: none;
}}

.{scope} scrolledwindow.idock-apps-scroll scrollbar {{
    opacity: 0;
    min-width: 0;
    min-height: 0;
}}

.{scope} .idock-app-slot {{
    padding: 0;
    margin: 0;
    background: transparent;
    background-image: none;
}}

.{scope} button.idock-app-btn {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    background-clip: padding-box;
    border: none;
    border-radius: {app_btn_radius}px;
    box-shadow: none;
    outline: none;
    padding: {btn_pad}px;
    margin: 0;
    min-width: {btn_min}px;
    min-height: {btn_min}px;
    transition:
        transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1),
        background-color {dur}ms ease,
        box-shadow {dur}ms ease;
}}

.{scope} .idock-dot {{
    min-width: 5px;
    min-height: 4px;
    border-radius: 999px;
    background-color: transparent;
    margin-top: 3px;
    transition:
        min-width {dur}ms cubic-bezier(0.22, 1, 0.36, 1),
        background-color {dur}ms ease;
}}

.{scope} .idock-dot.running {{
    background-color: {dot_running};
}}

.{scope} .idock-dot.focused {{
    min-width: 12px;
    background-color: {dot_focused};
}}

.{scope} .idock-dot.urgent {{
    min-width: 8px;
    background-color: {dot_urgent};
}}

.{scope} .idock-separator {{
    background-color: {divider};
    min-width: 1px;
    margin: 6px {sep_mx}px 8px {sep_mx}px;
    border-radius: 1px;
}}

.{scope} .idock-actions-box {{
    margin-left: {actions_ml}px;
    margin-bottom: {actions_mb}px;
    background: transparent;
    background-image: none;
}}

.{scope} button.idock-action-btn {{
    min-width: {btn_size}px;
    min-height: {btn_size}px;
    padding: 0;
    margin: 0;
    border-radius: {action_radius}px;
    background-color: {action_bg};
    background-image: none;
    background-clip: padding-box;
    border: 1px solid {action_border};
    color: {action_fg};
    outline: none;
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.10);
    transition:
        transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1),
        background-color {dur}ms ease,
        color {dur}ms ease,
        border-color {dur}ms ease,
        box-shadow {dur}ms ease;
}}

.{scope} button.idock-close-btn.no-window {{
    color: {disabled_fg};
    opacity: 0.72;
}}

.{scope} button.idock-action-btn:disabled {{
    color: {disabled_fg};
    opacity: 0.65;
    transform: none;
}}

.{scope} .idock-reveal-strip {{
    min-width: {trigger_width}px;
    min-height: {trigger_height}px;
    background: transparent;
    background-color: transparent;
    background-image: none;
}}

.{scope} .idock-reveal-handle {{
    min-width: {handle_width}px;
    min-height: {handle_height}px;
    margin-bottom: 2px;
    border-radius: 999px;
    background-color: {handle_bg};
    border: 1px solid {handle_border};
    box-shadow: 0 1px 4px rgba(0, 0, 0, 0.25);
    transition:
        background-color {dur}ms ease,
        min-width {dur}ms cubic-bezier(0.22, 1, 0.36, 1);
}}

.{scope} .idock-reveal-strip:hover .idock-reveal-handle {{
    min-width: {handle_hover_width}px;
}}

popover.idock-popover.{scope} > contents {{
    background-color: {popover_bg};
    background-image: none;
    background-clip: padding-box;
    color: {popover_fg};
    border: 1px solid {popover_border};
    border-radius: 16px;
    padding: 6px;
    box-shadow: 0 12px 28px rgba(0, 0, 0, 0.30);
}}

popover.idock-popover.{scope} button.idock-menu-item {{
    background: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    border-radius: 10px;
    min-height: {menu_min_height}px;
    padding: 8px 14px;
    color: {popover_fg};
}}

popover.idock-popover.{scope} button.idock-menu-item:hover,
popover.idock-popover.{scope} button.idock-menu-item:active {{
    background-color: {item_hover};
    background-image: none;
    box-shadow: none;
}}

popover.idock-popover.{scope} button.idock-menu-item.destructive:hover,
popover.idock-popover.{scope} button.idock-menu-item.destructive:active {{
    background-color: {destructive_hover_bg};
    background-image: none;
    color: {close_hover_fg};
}}

tooltip,
tooltip.background {{
    background-color: {popover_bg};
    background-image: none;
    color: {popover_fg};
    border: 1px solid {popover_border};
    border-radius: 10px;
    padding: 4px 10px;
    box-shadow: none;
    outline: none;
}}

tooltip label {{
    color: {popover_fg};
}}

window.idock-drawer-window.{scope},
window.idock-drawer-window.background.{scope},
window.idock-drawer-window.csd.{scope} {{
    background-color: {drawer_bg};
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
}}

.{scope} .idock-drawer-content {{
    padding: {drawer_pad_y}px {drawer_pad_x}px;
}}

.{scope} .idock-drawer-header {{
    margin-bottom: 14px;
}}

.{scope} entry.idock-drawer-search {{
    background-color: {drawer_search_bg};
    background-image: none;
    color: {popover_fg};
    border: 1px solid {popover_border};
    border-radius: 999px;
    min-height: 44px;
    padding: 0 14px;
    box-shadow: none;
}}

.{scope} entry.idock-drawer-search:focus-within {{
    border-color: {action_fg};
}}

.{scope} button.idock-drawer-close-btn {{
    min-width: 44px;
    min-height: 44px;
    padding: 0;
    margin: 0;
    border-radius: {drawer_close_radius}px;
    background-color: {drawer_search_bg};
    background-image: none;
    background-clip: padding-box;
    border: 1px solid {popover_border};
    color: {popover_fg};
    outline: none;
    box-shadow: none;
}}

.{scope} scrolledwindow.idock-drawer-scroll,
.{scope} scrolledwindow.idock-drawer-scroll > viewport {{
    background: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
}}

.{scope} button.idock-drawer-tile {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    border: none;
    border-radius: 18px;
    box-shadow: none;
    outline: none;
    padding: 10px 6px;
    color: {popover_fg};
    transition:
        transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1),
        background-color {dur}ms ease,
        box-shadow {dur}ms ease;
}}

.{scope} .idock-drawer-label {{
    color: {popover_fg};
    font-size: 12px;
    margin-top: 6px;
}}

.{scope} .idock-drawer-empty {{
    color: {disabled_fg};
    font-size: 15px;
    padding: 40px 16px;
}}

popover.idock-tray-popover.{scope} > contents {{
    padding: 12px;
}}

.{scope} .idock-tray-root {{
    color: {popover_fg};
    background: transparent;
}}

.{scope} .idock-tray-title {{
    font-size: 13px;
    font-weight: 700;
    color: {popover_fg};
}}

.{scope} .idock-tray-clock {{
    font-size: 12px;
    font-weight: 600;
    color: {disabled_fg};
}}

.{scope} .idock-tray-badge {{
    font-size: 11px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    background-color: {action_bg};
    border: 1px solid {popover_border};
    color: {popover_fg};
}}

.{scope} .idock-stack-card {{
    background-color: {drawer_search_bg};
    border: 1px solid {popover_border};
    border-radius: 12px;
    padding: 8px 10px;
}}

.{scope} .idock-stack-label {{
    font-size: 11px;
    font-weight: 700;
    color: {disabled_fg};
}}

.{scope} .idock-stack-value {{
    font-size: 12px;
    font-weight: 600;
    color: {popover_fg};
}}

.{scope} .idock-stack-detail {{
    font-size: 11px;
    color: {disabled_fg};
}}

.{scope} progressbar.idock-stack-bar trough {{
    min-height: 5px;
    border-radius: 999px;
    background-color: {divider};
    border: none;
}}

.{scope} progressbar.idock-stack-bar progress {{
    min-height: 5px;
    border-radius: 999px;
    background-color: {action_fg};
    border: none;
}}

.{scope} button.idock-tray-meta-toggle {{
    background: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    padding: 2px 4px;
    min-height: 0;
    font-size: 11px;
    font-weight: 600;
    color: {disabled_fg};
}}

.{scope} button.idock-tray-meta-toggle:hover {{
    color: {popover_fg};
}}

.{scope} .idock-tray-sep {{
    background-color: {divider};
    min-height: 1px;
    margin: 2px 0;
}}

.{scope} .idock-tray-section-label {{
    font-size: 11px;
    font-weight: 700;
    color: {disabled_fg};
}}

.{scope} .idock-tray-count {{
    font-size: 11px;
    font-weight: 600;
    color: {disabled_fg};
}}

.{scope} scrolledwindow.idock-tray-scroll,
.{scope} scrolledwindow.idock-tray-scroll > viewport {{
    background: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
}}

.{scope} button.idock-tray-row {{
    background-color: {drawer_search_bg};
    background-image: none;
    border: 1px solid {popover_border};
    border-radius: 11px;
    box-shadow: none;
    outline: none;
    padding: 7px 10px;
    min-height: {menu_min_height}px;
    color: {popover_fg};
    transition: transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1);
}}

.{scope} button.idock-tray-row:hover {{
    background-color: {drawer_search_bg};
    background-image: none;
    border-color: {popover_border};
    box-shadow: none;
    outline: none;
    transform: translateY(-1px) scale(1.015);
}}

.{scope} .idock-tray-row-label {{
    font-size: 12px;
    color: {popover_fg};
}}

.{scope} .idock-tray-chevron {{
    font-size: 14px;
    color: {disabled_fg};
}}

.{scope} .idock-tray-empty {{
    font-size: 11px;
    color: {disabled_fg};
    padding: 8px 4px;
}}

.{scope} button.idock-tray-btn.has-attention {{
    border-color: {dot_urgent};
}}
{launch_bounce_css}
{interaction_css}
"#,
        scope = scope,
        drawer_bg = if is_dark {
            "rgba(16, 16, 22, 0.90)"
        } else {
            "rgba(244, 245, 250, 0.92)"
        },
        drawer_search_bg = drawer_search_bg,
        drawer_pad_y = if layout.is_compact { 18 } else { 32 },
        drawer_pad_x = if layout.is_compact { 12 } else { 36 },
        outer_top = outer_top,
        outer_px = layout.outer_padding_x,
        margin_bottom = config.margin_bottom,
        pill_top = pill_top,
        pill_bottom = pill_bottom,
        radius = layout.corner_radius,
        pill_border = palette.pill_border,
        pill_inset = palette.pill_inset,
        pill_shadow = palette.pill_shadow,
        py = layout.padding_y,
        px = layout.padding_x,
        bounce_room = bounce_room,
        btn_pad = layout.btn_padding,
        btn_min = layout.app_btn_content,
        app_btn_radius = app_btn_radius,
        dur = dur,
        dot_running = palette.dot_running,
        dot_focused = palette.dot_focused,
        dot_urgent = palette.dot_urgent,
        sep_mx = layout.sep_margin_x,
        divider = palette.divider,
        actions_ml = actions_margin_left,
        actions_mb = actions_margin_bottom,
        btn_size = layout.action_btn_size,
        action_radius = action_radius,
        action_bg = palette.action_bg,
        action_border = palette.action_border,
        action_fg = palette.action_fg,
        destructive_hover_bg = palette.destructive_hover_bg,
        close_hover_fg = palette.close_hover_fg,
        disabled_fg = palette.disabled_fg,
        trigger_width = layout.trigger_width,
        trigger_height = config.auto_hide_trigger_height,
        handle_width = layout.handle_width,
        handle_hover_width =
            (layout.handle_width + 20).min((layout.trigger_width - 8).max(layout.handle_width)),
        handle_height = layout.handle_height,
        handle_bg = palette.handle_bg,
        handle_border = palette.handle_border,
        menu_min_height = menu_min_height,
        popover_bg = palette.popover_bg,
        popover_border = palette.popover_border,
        popover_fg = palette.popover_fg,
        item_hover = palette.item_hover,
        drawer_close_radius = drawer_close_radius,
        launch_bounce_css = launch_bounce_css,
        interaction_css = interaction_css,
    )
}

struct Palette {
    pill_border: &'static str,
    pill_inset: &'static str,
    pill_shadow: &'static str,
    divider: &'static str,
    item_hover: &'static str,
    dot_running: &'static str,
    dot_focused: &'static str,
    dot_urgent: &'static str,
    action_bg: &'static str,
    action_border: &'static str,
    action_fg: &'static str,
    destructive_hover_bg: &'static str,
    close_hover_fg: &'static str,
    disabled_fg: &'static str,
    popover_bg: &'static str,
    popover_border: &'static str,
    popover_fg: &'static str,
    handle_bg: &'static str,
    handle_border: &'static str,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_dark_and_light_css() {
        let cfg = Config {
            touch_mode: false,
            ..Default::default()
        };
        let layout = compute_layout(&cfg, None, cfg.pinned.len());
        let dark = generate_css(&cfg, true, &layout, "idock-mon-0");
        let light = generate_css(&cfg, false, &layout, "idock-mon-1");
        assert!(dark.contains(".idock-mon-0 .idock-pill"));
        assert!(dark.contains(".idock-mon-0 button.idock-app-btn:hover"));
        assert!(dark.contains(".idock-mon-0 button.idock-app-btn.focused"));
        assert!(dark.contains(".idock-mon-0 .idock-reveal-handle"));
        assert!(dark.contains(".idock-mon-0 scrolledwindow.idock-apps-scroll"));
        assert!(dark.contains(".idock-mon-0 .idock-apps-inner"));
        assert!(dark.contains("window.idock-window.csd.idock-mon-0"));
        assert!(dark.contains("background-clip: padding-box;"));
        assert!(light.contains(".idock-mon-1 .idock-pill"));
        assert!(light.contains("rgba(252, 252, 255"));
        assert_ne!(dark, light);
    }

    #[test]
    fn removes_hover_highlights_and_emits_launch_bounce() {
        let cfg = Config {
            touch_mode: false,
            icon_size: 52,
            ..Default::default()
        };
        let layout = compute_layout(&cfg, Some(1920), cfg.pinned.len());
        assert_eq!(layout.app_btn_outer(), 60);
        assert_eq!(layout.action_btn_outer(), 50);
        let css = generate_css(&cfg, true, &layout, "idock-mon-0");
        assert!(css.contains("border-radius: 30px;"));
        assert!(css.contains("border-radius: 25px;"));
        assert!(css.contains("transform: translateY(-4px) scale(1.12);"));
        assert!(css.contains("transform: translateY(-2px) scale(1.07);"));
        assert!(!css.contains("button.idock-close-btn:hover"));
        assert!(!css.contains("inset 0 0 0 1px"));
        assert!(!css.contains("rgba(255, 69, 58, 0.46)"));
        assert!(css.contains("@keyframes idock-bounce-idock-mon-0"));
        assert!(css.contains(".idock-mon-0 button.idock-app-btn.launching .idock-app-icon"));
        assert!(css.contains("margin-top: -12px;"));
        assert!(css.contains("padding-top: 12px;"));

        let no_anim_cfg = Config {
            animation_duration_ms: 0,
            ..cfg
        };
        let no_anim_css = generate_css(&no_anim_cfg, true, &layout, "idock-mon-0");
        assert!(!no_anim_css.contains("@keyframes idock-bounce-idock-mon-0"));
    }

    #[test]
    fn disables_icon_and_button_highlights_in_touch_mode() {
        let cfg = Config {
            touch_mode: true,
            ..Default::default()
        };
        let layout = compute_layout(&cfg, None, cfg.pinned.len());
        let css = generate_css(&cfg, true, &layout, "idock-mon-0");
        assert!(css.contains(".idock-mon-0 button.idock-app-btn.focused"));
        assert!(css.contains("background-color: transparent;"));
        assert!(!css.contains("button.idock-close-btn:hover"));
        assert!(css.contains(".idock-mon-0 button.idock-drawer-tile:hover"));
        assert!(css.contains(".idock-mon-0 .idock-dot.focused"));
        assert!(css.contains("@keyframes idock-bounce-idock-mon-0"));
        assert!(css.contains("outline-width: 0;"));
    }

    #[test]
    fn fits_iphone_7_portrait_375px_and_caps_many_icons() {
        let cfg = Config::default();
        let action_count = i32::from(cfg.show_app_drawer)
            + i32::from(cfg.show_tray_button)
            + i32::from(cfg.show_back_button)
            + i32::from(cfg.show_close_button);
        assert_eq!(action_count, 4);
        let layout = compute_layout(&cfg, Some(375), 4);
        assert!(layout.is_compact);
        assert!(
            layout.estimated_total_width(4, action_count, true) <= 375,
            "expected <= 375px, got {}px (icon_size={}, touch_action={})",
            layout.estimated_total_width(4, action_count, true),
            layout.icon_size,
            layout.action_btn_size
        );
        assert!(layout.trigger_width <= 375);
        assert_eq!(layout.apps_min_width, layout.apps_natural_width(4));
        assert!(layout.apps_min_width > 0);
        assert!(layout.apps_min_height >= layout.app_btn_outer());

        // Even with 10 pinned apps on a 250px screen (iPhone 7 at scale 3), scroll cap fits
        // and min_content_width stays pinned to apps_max_width so icons never collapse.
        let tiny = compute_layout(&cfg, Some(250), 10);
        let capped_total = tiny.chrome_width()
            + tiny.apps_max_width
            + tiny.sep_width(true)
            + tiny.actions_width(action_count);
        assert!(
            capped_total <= 250,
            "expected capped dock <= 250px, got {capped_total}px"
        );
        assert_eq!(tiny.apps_min_width, tiny.apps_max_width);
        assert!(tiny.trigger_width <= 250);
    }

    #[test]
    fn preserves_desktop_sizing_when_wide_monitor() {
        let cfg = Config::default();
        let layout = compute_layout(&cfg, Some(1920), 4);
        assert!(!layout.is_compact);
        assert_eq!(layout.icon_size, 48);
        assert_eq!(layout.outer_padding_x, 16);
        assert_eq!(layout.apps_min_width, layout.apps_natural_width(4));
    }

    #[test]
    fn applies_custom_bg_color_and_auto_contrast() {
        let mut light_cfg = Config {
            bg_color: Some("#f5f5fa".into()),
            theme: ThemeMode::Auto,
            ..Default::default()
        };
        let layout = compute_layout(&light_cfg, None, light_cfg.pinned.len());
        assert!(!resolve_is_dark(&light_cfg, true));
        let light_css = generate_css(&light_cfg, false, &layout, "idock-mon-0");
        assert!(light_css.contains("background-image: linear-gradient(180deg, rgba(246, 246, 251"));

        light_cfg.bg_color = Some("rgba(16, 24, 40, 0.85)".into());
        assert!(resolve_is_dark(&light_cfg, false));
        let dark_css = generate_css(&light_cfg, true, &layout, "idock-mon-0");
        assert!(dark_css.contains("0.91"));
        assert!(dark_css.contains("0.81"));
    }

    #[test]
    fn enforces_touch_min_target_sizing() {
        let cfg = Config {
            icon_size: 32,
            touch_mode: true,
            touch_min_target: 56,
            ..Default::default()
        };
        let layout = compute_layout(&cfg, None, cfg.pinned.len());
        let css = generate_css(&cfg, true, &layout, "idock-mon-0");
        assert!(css.contains("min-width: 56px;"));
        assert!(css.contains("min-height: 40px;"));
    }

    #[test]
    fn resolves_theme_mode() {
        let dark_cfg = Config {
            theme: ThemeMode::Dark,
            ..Default::default()
        };
        let light_cfg = Config {
            theme: ThemeMode::Light,
            ..Default::default()
        };
        let auto_cfg = Config {
            theme: ThemeMode::Auto,
            ..Default::default()
        };
        assert!(resolve_is_dark(&dark_cfg, false));
        assert!(!resolve_is_dark(&light_cfg, true));
        assert!(resolve_is_dark(&auto_cfg, true));
        assert!(!resolve_is_dark(&auto_cfg, false));
    }
}
