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
    let (pill_base_bg, pill_sheen) = if let Some(bg) = custom_bg {
        let base_alpha = bg.a.unwrap_or(opacity).clamp(0.05, 1.0);
        let sheen = if is_dark {
            "linear-gradient(135deg, rgba(255, 255, 255, 0.19) 0%, rgba(255, 255, 255, 0.06) 46%, rgba(255, 255, 255, 0.04) 72%, rgba(255, 255, 255, 0.13) 100%)"
        } else {
            "linear-gradient(135deg, rgba(255, 255, 255, 0.56) 0%, rgba(255, 255, 255, 0.22) 48%, rgba(255, 255, 255, 0.14) 74%, rgba(255, 255, 255, 0.36) 100%)"
        };
        (bg.to_css_rgba_shifted(0.0, base_alpha), sheen)
    } else if is_dark {
        // Replicate eww.scss Liquid Glass ($bg: #1F1E25 tint + 135deg refractive sheen).
        let backing = (opacity * 0.48).clamp(0.16, 0.62);
        (
            format!("rgba(31, 30, 37, {backing:.2})"),
            "linear-gradient(135deg, rgba(255, 255, 255, 0.19) 0%, rgba(255, 255, 255, 0.06) 46%, rgba(255, 255, 255, 0.04) 72%, rgba(255, 255, 255, 0.13) 100%)",
        )
    } else {
        let backing = (opacity * 0.58).clamp(0.20, 0.80);
        (
            format!("rgba(244, 246, 255, {backing:.2})"),
            "linear-gradient(135deg, rgba(255, 255, 255, 0.64) 0%, rgba(255, 255, 255, 0.28) 48%, rgba(255, 255, 255, 0.18) 74%, rgba(255, 255, 255, 0.44) 100%)",
        )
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

    let bounce_high = if layout.is_compact { 7 } else { 10 };
    let bounce_low = if layout.is_compact { 3 } else { 5 };
    let bounce_room = bounce_high + 2;

    let palette = if is_dark {
        Palette {
            glass_gradient: "linear-gradient(135deg, rgba(255, 255, 255, 0.19) 0%, rgba(255, 255, 255, 0.06) 46%, rgba(255, 255, 255, 0.04) 72%, rgba(255, 255, 255, 0.13) 100%)",
            orb_gradient: "linear-gradient(145deg, rgba(255, 255, 255, 0.16) 0%, rgba(255, 255, 255, 0.05) 100%)",
            cc_glass_gradient: "linear-gradient(180deg, rgba(255, 255, 255, 0.17) 0%, rgba(255, 255, 255, 0.08) 100%)",
            pill_border_top: "rgba(255, 255, 255, 0.50)",
            pill_border_left: "rgba(255, 255, 255, 0.34)",
            pill_border_right: "rgba(255, 255, 255, 0.16)",
            pill_border_bottom: "rgba(255, 255, 255, 0.26)",
            orb_border_top: "rgba(255, 255, 255, 0.42)",
            orb_border_left: "rgba(255, 255, 255, 0.28)",
            orb_border_right: "rgba(255, 255, 255, 0.12)",
            orb_border_bottom: "rgba(255, 255, 255, 0.20)",
            glass_shadow: "inset 0 1px 0 rgba(255, 255, 255, 0.48), 0 4px 12px rgba(0, 0, 0, 0.22)",
            orb_shadow: "inset 0 1px 1px rgba(255, 255, 255, 0.42), inset 0 -1px 1px rgba(0, 0, 0, 0.10)",
            cc_glass_shadow: "inset 0 1px 0 rgba(255, 255, 255, 0.24), inset 0 -1px 0 rgba(0, 0, 0, 0.22), 0 2px 6px rgba(0, 0, 0, 0.30)",
            pearl_gradient: "linear-gradient(180deg, rgba(255, 255, 255, 0.96) 0%, rgba(232, 239, 252, 0.86) 100%)",
            pearl_shadow: "inset 0 1px 2px rgba(255, 255, 255, 0.95), 0 0 10px rgba(255, 255, 255, 0.18)",
            divider: "rgba(255, 255, 255, 0.18)",
            item_hover: "rgba(255, 255, 255, 0.16)",
            dot_running: "rgba(255, 255, 255, 0.62)",
            dot_focused: "rgba(255, 255, 255, 0.96)",
            dot_urgent: "#ff6961",
            action_fg: "rgba(255, 255, 255, 0.94)",
            action_shadow: "0 1px 3px rgba(0, 0, 0, 0.38)",
            destructive_gradient: "linear-gradient(145deg, rgba(255, 82, 72, 0.92) 0%, rgba(218, 48, 42, 0.85) 100%)",
            destructive_border: "rgba(255, 170, 160, 0.65)",
            close_hover_fg: "#ffffff",
            disabled_fg: "rgba(205, 214, 244, 0.62)",
            popover_bg: "rgba(31, 30, 37, 0.78)",
            popover_fg: "#cdd6f4",
            drawer_bg: "rgba(12, 14, 22, 0.56)",
            drawer_gradient: "linear-gradient(180deg, rgba(255, 255, 255, 0.06) 0%, rgba(10, 12, 20, 0.04) 45%, rgba(8, 10, 18, 0.18) 100%)",
            card_bg: "rgba(31, 30, 37, 0.24)",
            handle_bg: "rgba(255, 255, 255, 0.80)",
            handle_border: "rgba(255, 255, 255, 0.50)",
        }
    } else {
        Palette {
            glass_gradient: "linear-gradient(135deg, rgba(255, 255, 255, 0.64) 0%, rgba(255, 255, 255, 0.28) 48%, rgba(255, 255, 255, 0.18) 74%, rgba(255, 255, 255, 0.44) 100%)",
            orb_gradient: "linear-gradient(145deg, rgba(255, 255, 255, 0.68) 0%, rgba(255, 255, 255, 0.34) 100%)",
            cc_glass_gradient: "linear-gradient(180deg, rgba(255, 255, 255, 0.72) 0%, rgba(235, 240, 252, 0.48) 100%)",
            pill_border_top: "rgba(255, 255, 255, 0.90)",
            pill_border_left: "rgba(255, 255, 255, 0.72)",
            pill_border_right: "rgba(24, 28, 38, 0.12)",
            pill_border_bottom: "rgba(24, 28, 38, 0.16)",
            orb_border_top: "rgba(255, 255, 255, 0.88)",
            orb_border_left: "rgba(255, 255, 255, 0.68)",
            orb_border_right: "rgba(24, 28, 38, 0.12)",
            orb_border_bottom: "rgba(24, 28, 38, 0.16)",
            glass_shadow: "inset 0 1px 0 rgba(255, 255, 255, 0.88), 0 4px 12px rgba(0, 0, 0, 0.14)",
            orb_shadow: "inset 0 1px 1px rgba(255, 255, 255, 0.86), inset 0 -1px 1px rgba(0, 0, 0, 0.06)",
            cc_glass_shadow: "inset 0 1px 0 rgba(255, 255, 255, 0.80), inset 0 -1px 0 rgba(0, 0, 0, 0.08), 0 2px 6px rgba(0, 0, 0, 0.12)",
            pearl_gradient: "linear-gradient(180deg, rgba(24, 28, 38, 0.84) 0%, rgba(44, 52, 72, 0.76) 100%)",
            pearl_shadow: "inset 0 1px 1px rgba(255, 255, 255, 0.24), 0 0 6px rgba(0, 0, 0, 0.12)",
            divider: "rgba(18, 22, 32, 0.14)",
            item_hover: "rgba(18, 22, 32, 0.09)",
            dot_running: "rgba(24, 28, 38, 0.48)",
            dot_focused: "rgba(24, 28, 38, 0.92)",
            dot_urgent: "#ff453a",
            action_fg: "rgba(24, 28, 38, 0.90)",
            action_shadow: "none",
            destructive_gradient: "linear-gradient(145deg, rgba(255, 82, 72, 0.94) 0%, rgba(218, 48, 42, 0.88) 100%)",
            destructive_border: "rgba(255, 170, 160, 0.65)",
            close_hover_fg: "#ffffff",
            disabled_fg: "rgba(24, 28, 38, 0.46)",
            popover_bg: "rgba(246, 248, 255, 0.82)",
            popover_fg: "#1f1e25",
            drawer_bg: "rgba(244, 246, 255, 0.72)",
            drawer_gradient: "linear-gradient(180deg, rgba(255, 255, 255, 0.26) 0%, rgba(235, 240, 252, 0.10) 45%, rgba(210, 218, 238, 0.22) 100%)",
            card_bg: "rgba(255, 255, 255, 0.28)",
            handle_bg: "rgba(31, 30, 37, 0.52)",
            handle_border: "rgba(255, 255, 255, 0.70)",
        }
    };

    let (handle_bg, handle_border, handle_shadow) = if let Some(color) =
        config.parsed_auto_hide_handle_color().ok().flatten()
    {
        let alpha = color.a.unwrap_or(1.0).clamp(0.0, 1.0);
        let bg = color.to_css_rgba_shifted(0.0, alpha);
        if alpha <= 0.0 {
            (bg, "transparent".to_string(), "none".to_string())
        } else {
            let border = color.to_css_rgba_shifted(0.0, (alpha * 0.75).clamp(0.0, 1.0));
            (bg, border, "0 1px 4px rgba(0, 0, 0, 0.25)".to_string())
        }
    } else {
        (
            palette.handle_bg.to_string(),
            palette.handle_border.to_string(),
            "inset 0 1px 0 rgba(255, 255, 255, 0.90), 0 1px 4px rgba(0, 0, 0, 0.25)".to_string(),
        )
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
    background-color: transparent;
    background-image: {orb_gradient};
    border-style: solid;
    border-width: 1px;
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    color: {action_fg};
    box-shadow: {orb_shadow};
    outline: none;
    outline-width: 0;
    transform: none;
}}

.{scope} button.idock-close-btn.no-window:hover,
.{scope} button.idock-close-btn.no-window:active,
.{scope} button.idock-close-btn.no-window:focus,
.{scope} button.idock-close-btn.no-window:focus-visible {{
    background-color: transparent;
    background-image: {orb_gradient};
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    color: {disabled_fg};
    opacity: 0.72;
    box-shadow: {orb_shadow};
    outline: none;
    outline-width: 0;
    transform: none;
}}

.{scope} button.idock-drawer-close-btn:hover,
.{scope} button.idock-drawer-close-btn:active,
.{scope} button.idock-drawer-close-btn:focus,
.{scope} button.idock-drawer-close-btn:focus-visible {{
    background-color: {card_bg};
    background-image: {glass_gradient};
    border-top-color: {pill_border_top};
    border-left-color: {pill_border_left};
    border-right-color: {pill_border_right};
    border-bottom-color: {pill_border_bottom};
    color: {popover_fg};
    box-shadow: {glass_shadow};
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

.{scope} button.idock-tray-bubble:hover,
.{scope} button.idock-tray-bubble:active,
.{scope} button.idock-tray-bubble:focus,
.{scope} button.idock-tray-bubble:focus-visible,
.{scope} button.idock-tray-back-btn:hover,
.{scope} button.idock-tray-back-btn:active,
.{scope} button.idock-tray-back-btn:focus,
.{scope} button.idock-tray-back-btn:focus-visible {{
    background-color: transparent;
    background-image: {orb_gradient};
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    box-shadow: {orb_shadow};
    outline: none;
    outline-width: 0;
    transform: none;
}}
"#,
            scope = scope,
            orb_gradient = palette.orb_gradient,
            orb_border_top = palette.orb_border_top,
            orb_border_left = palette.orb_border_left,
            orb_border_right = palette.orb_border_right,
            orb_border_bottom = palette.orb_border_bottom,
            orb_shadow = palette.orb_shadow,
            glass_gradient = palette.glass_gradient,
            pill_border_top = palette.pill_border_top,
            pill_border_left = palette.pill_border_left,
            pill_border_right = palette.pill_border_right,
            pill_border_bottom = palette.pill_border_bottom,
            glass_shadow = palette.glass_shadow,
            card_bg = palette.card_bg,
            action_fg = palette.action_fg,
            disabled_fg = palette.disabled_fg,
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
    background-color: transparent;
    background-image: {orb_gradient};
    border-style: solid;
    border-width: 1px;
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    color: {action_fg};
    box-shadow: {orb_shadow};
    outline: none;
    outline-width: 0;
    transform: translateY(-2px) scale(1.07);
}}

.{scope} button.idock-action-btn:active {{
    background-color: transparent;
    background-image: {orb_gradient};
    border-style: solid;
    border-width: 1px;
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    color: {action_fg};
    box-shadow: {orb_shadow};
    outline: none;
    outline-width: 0;
    transform: scale(0.91);
}}

.{scope} button.idock-action-btn:focus,
.{scope} button.idock-action-btn:focus-visible {{
    background-color: transparent;
    background-image: {orb_gradient};
    border-style: solid;
    border-width: 1px;
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    color: {action_fg};
    box-shadow: {orb_shadow};
    outline: none;
    outline-width: 0;
}}

.{scope} button.idock-close-btn.no-window:hover,
.{scope} button.idock-close-btn.no-window:active,
.{scope} button.idock-close-btn.no-window:focus,
.{scope} button.idock-close-btn.no-window:focus-visible {{
    background-color: transparent;
    background-image: {orb_gradient};
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    color: {disabled_fg};
    opacity: 0.72;
    box-shadow: {orb_shadow};
    outline: none;
    outline-width: 0;
}}

.{scope} button.idock-drawer-close-btn:hover {{
    background-color: {card_bg};
    background-image: {glass_gradient};
    border-top-color: {pill_border_top};
    border-left-color: {pill_border_left};
    border-right-color: {pill_border_right};
    border-bottom-color: {pill_border_bottom};
    color: {popover_fg};
    box-shadow: {glass_shadow};
    outline: none;
    outline-width: 0;
    transform: scale(1.07);
}}

.{scope} button.idock-drawer-close-btn:active {{
    background-color: {card_bg};
    background-image: {glass_gradient};
    border-top-color: {pill_border_top};
    border-left-color: {pill_border_left};
    border-right-color: {pill_border_right};
    border-bottom-color: {pill_border_bottom};
    color: {popover_fg};
    box-shadow: {glass_shadow};
    outline: none;
    outline-width: 0;
    transform: scale(0.91);
}}

.{scope} button.idock-drawer-close-btn:focus,
.{scope} button.idock-drawer-close-btn:focus-visible {{
    background-color: {card_bg};
    background-image: {glass_gradient};
    border-top-color: {pill_border_top};
    border-left-color: {pill_border_left};
    border-right-color: {pill_border_right};
    border-bottom-color: {pill_border_bottom};
    color: {popover_fg};
    box-shadow: {glass_shadow};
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
            orb_gradient = palette.orb_gradient,
            orb_border_top = palette.orb_border_top,
            orb_border_left = palette.orb_border_left,
            orb_border_right = palette.orb_border_right,
            orb_border_bottom = palette.orb_border_bottom,
            orb_shadow = palette.orb_shadow,
            glass_gradient = palette.glass_gradient,
            pill_border_top = palette.pill_border_top,
            pill_border_left = palette.pill_border_left,
            pill_border_right = palette.pill_border_right,
            pill_border_bottom = palette.pill_border_bottom,
            glass_shadow = palette.glass_shadow,
            card_bg = palette.card_bg,
            action_fg = palette.action_fg,
            disabled_fg = palette.disabled_fg,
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
    font-family: "MesloLGLDZ Nerd Font Regular", "MesloLGLDZ Nerd Font", monospace;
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
    background-color: {pill_base_bg};
    background-image: {pill_sheen};
    background-clip: padding-box;
    border-radius: {radius}px;
    border-style: solid;
    border-width: 1px;
    border-top-color: {pill_border_top};
    border-left-color: {pill_border_left};
    border-right-color: {pill_border_right};
    border-bottom-color: {pill_border_bottom};
    box-shadow: {glass_shadow};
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
    border-radius: 999px;
    box-shadow: none;
    outline: none;
    padding: 0;
    margin: 0;
    min-width: 0;
    min-height: 0;
    transition: transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1);
}}

.{scope} .idock-app-icon {{
    min-width: {btn_min}px;
    min-height: {btn_min}px;
    padding: {btn_pad}px;
    border-radius: 999px;
    background: transparent;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
}}

.{scope} .idock-app-icon-clip {{
    border-radius: 999px;
    padding: 0;
    margin: 0;
    background: transparent;
    background-image: none;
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
    box-shadow: 0 0 8px rgba(255, 255, 255, 0.35);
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
    border-radius: 999px;
    background-color: transparent;
    background-image: {orb_gradient};
    background-clip: padding-box;
    border-style: solid;
    border-width: 1px;
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    color: {action_fg};
    text-shadow: {action_shadow};
    outline: none;
    box-shadow: {orb_shadow};
    transition: transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1);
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
    box-shadow: {handle_shadow};
    transition:
        background-color {dur}ms ease,
        min-width {dur}ms cubic-bezier(0.22, 1, 0.36, 1);
}}

.{scope} .idock-reveal-strip:hover .idock-reveal-handle {{
    min-width: {handle_hover_width}px;
}}

popover.idock-popover.{scope} > contents {{
    background-color: {popover_bg};
    background-image: {glass_gradient};
    background-clip: padding-box;
    color: {popover_fg};
    border-style: solid;
    border-width: 1px;
    border-top-color: {pill_border_top};
    border-left-color: {pill_border_left};
    border-right-color: {pill_border_right};
    border-bottom-color: {pill_border_bottom};
    border-radius: 26px;
    padding: 8px;
    box-shadow: {glass_shadow};
    font-family: "MesloLGLDZ Nerd Font Regular", "MesloLGLDZ Nerd Font", monospace;
}}

popover.idock-popover.{scope} button.idock-menu-item {{
    background: transparent;
    background-image: none;
    border: 1px solid transparent;
    box-shadow: none;
    outline: none;
    border-radius: 999px;
    min-height: {menu_min_height}px;
    padding: 8px 14px;
    color: {popover_fg};
    text-shadow: {action_shadow};
}}

popover.idock-popover.{scope} button.idock-menu-item:hover,
popover.idock-popover.{scope} button.idock-menu-item:active {{
    background-color: {item_hover};
    background-image: {cc_glass_gradient};
    border-color: {pill_border_right};
    box-shadow: {cc_glass_shadow};
}}

popover.idock-popover.{scope} button.idock-menu-item.destructive:hover,
popover.idock-popover.{scope} button.idock-menu-item.destructive:active {{
    background-color: transparent;
    background-image: {destructive_gradient};
    border-color: {destructive_border};
    color: {close_hover_fg};
    box-shadow: {glass_shadow};
}}

popover.idock-popover.{scope} button.idock-menu-item:disabled {{
    opacity: 0.52;
}}

.{scope} .idock-menu-toggle {{
    font-size: 12px;
    color: {popover_fg};
}}

tooltip,
tooltip.background {{
    background-color: {popover_bg};
    background-image: {cc_glass_gradient};
    color: {popover_fg};
    border-style: solid;
    border-width: 1px;
    border-top-color: {pill_border_top};
    border-left-color: {pill_border_left};
    border-right-color: {pill_border_right};
    border-bottom-color: {pill_border_bottom};
    border-radius: 999px;
    padding: 4px 12px;
    box-shadow: {cc_glass_shadow};
    outline: none;
    font-family: "MesloLGLDZ Nerd Font Regular", "MesloLGLDZ Nerd Font", monospace;
    font-size: 11px;
}}

tooltip label {{
    color: {popover_fg};
}}

window.idock-drawer-window.{scope},
window.idock-drawer-window.background.{scope},
window.idock-drawer-window.csd.{scope} {{
    background-color: {drawer_bg};
    background-image: {drawer_gradient};
    border: none;
    box-shadow: none;
    outline: none;
    color: {popover_fg};
    font-family: "MesloLGLDZ Nerd Font Regular", "MesloLGLDZ Nerd Font", monospace;
}}

.{scope} .idock-drawer-content {{
    padding: {drawer_pad_y}px {drawer_pad_x}px;
}}

.{scope} .idock-drawer-header {{
    margin-bottom: 18px;
}}

.{scope} entry.idock-drawer-search {{
    background-color: {card_bg};
    background-image: {glass_gradient};
    color: {popover_fg};
    border-style: solid;
    border-width: 1px;
    border-top-color: {pill_border_top};
    border-left-color: {pill_border_left};
    border-right-color: {pill_border_right};
    border-bottom-color: {pill_border_bottom};
    border-radius: 999px;
    min-height: 44px;
    padding: 0 16px;
    box-shadow: {glass_shadow};
    text-shadow: {action_shadow};
}}

.{scope} entry.idock-drawer-search:focus-within {{
    border-top-color: {popover_fg};
    border-bottom-color: {pill_border_top};
}}

.{scope} button.idock-drawer-close-btn {{
    min-width: 44px;
    min-height: 44px;
    padding: 0;
    margin: 0;
    border-radius: 999px;
    background-color: {card_bg};
    background-image: {glass_gradient};
    background-clip: padding-box;
    border-style: solid;
    border-width: 1px;
    border-top-color: {pill_border_top};
    border-left-color: {pill_border_left};
    border-right-color: {pill_border_right};
    border-bottom-color: {pill_border_bottom};
    color: {popover_fg};
    text-shadow: {action_shadow};
    outline: none;
    box-shadow: {glass_shadow};
    transition: transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1);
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
    transition: transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1);
}}

.{scope} .idock-drawer-label {{
    color: {popover_fg};
    font-size: 12px;
    margin-top: 6px;
    text-shadow: {action_shadow};
}}

.{scope} .idock-drawer-empty {{
    color: {disabled_fg};
    font-size: 15px;
    padding: 40px 16px;
}}

popover.idock-tray-popover.{scope} > contents {{
    padding: 14px;
    border-radius: 28px;
}}

.{scope} .idock-tray-root {{
    color: {popover_fg};
    background: transparent;
}}

.{scope} .idock-tray-title {{
    font-size: 13px;
    font-weight: 700;
    color: {popover_fg};
    text-shadow: {action_shadow};
}}

.{scope} .idock-tray-time-row {{
    margin-top: -2px;
}}

.{scope} .idock-tray-clock {{
    font-size: 11px;
    font-weight: 600;
    color: {disabled_fg};
    background-image: {cc_glass_gradient};
    border: 1px solid {pill_border_right};
    border-radius: 999px;
    padding: 3px 10px;
    box-shadow: {cc_glass_shadow};
}}

.{scope} button.idock-tray-date-btn {{
    font-size: 11px;
    font-weight: 600;
    color: {popover_fg};
    background-color: transparent;
    background-image: {cc_glass_gradient};
    border: 1px solid {pill_border_right};
    border-radius: 999px;
    padding: 3px 10px;
    min-height: 0;
    box-shadow: {cc_glass_shadow};
    outline: none;
    text-shadow: {action_shadow};
    transition: transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1);
}}

.{scope} button.idock-tray-date-btn:hover {{
    background-color: transparent;
    background-image: {cc_glass_gradient};
    border-color: {pill_border_top};
    box-shadow: {cc_glass_shadow};
    transform: translateY(-1px) scale(1.03);
}}

.{scope} .idock-tray-badge {{
    font-size: 11px;
    font-weight: 600;
    padding: 2px 9px;
    border-radius: 999px;
    background-image: {cc_glass_gradient};
    border: 1px solid {pill_border_right};
    color: {popover_fg};
    box-shadow: {cc_glass_shadow};
}}

.{scope} .idock-stat-orb-grid {{
    padding: 4px 0 2px 0;
}}

.{scope} .idock-stat-orb {{
    min-width: 70px;
    min-height: 70px;
    padding: 0;
    margin: 0;
    border-radius: 999px;
    background-color: {card_bg};
    background-image: {glass_gradient};
    background-clip: padding-box;
    border-style: solid;
    border-width: 1px;
    border-top-color: {pill_border_top};
    border-left-color: {pill_border_left};
    border-right-color: {pill_border_right};
    border-bottom-color: {pill_border_bottom};
    box-shadow: {glass_shadow};
    color: {popover_fg};
}}

.{scope} .idock-stat-orb.compact {{
    min-width: 62px;
    min-height: 62px;
}}

.{scope} .idock-stat-orb-icon {{
    color: {popover_fg};
}}

.{scope} .idock-stat-orb-val {{
    font-size: 12px;
    font-weight: 700;
    color: {popover_fg};
    text-shadow: {action_shadow};
}}

.{scope} .idock-net-orb-val {{
    font-size: 10px;
    font-weight: 700;
    color: {popover_fg};
    text-shadow: {action_shadow};
}}

.{scope} .idock-stat-orb-name {{
    font-size: 9px;
    font-weight: 600;
    color: {disabled_fg};
    text-shadow: {action_shadow};
}}

.{scope} .idock-stack-card {{
    background-color: {card_bg};
    background-image: {glass_gradient};
    border-style: solid;
    border-width: 1px;
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    border-radius: 18px;
    padding: 9px 12px;
    box-shadow: {orb_shadow};
}}

.{scope} .idock-stack-detail {{
    font-size: 10px;
    color: {disabled_fg};
}}

window.idock-calendar-window.{scope},
window.idock-calendar-window.background.{scope},
window.idock-calendar-window.csd.{scope} {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    font-family: "MesloLGLDZ Nerd Font Regular", "MesloLGLDZ Nerd Font", monospace;
}}

.{scope} .idock-calendar-card {{
    background-color: {popover_bg};
    background-image: {glass_gradient};
    background-clip: padding-box;
    color: {popover_fg};
    border-style: solid;
    border-width: 1px;
    border-top-color: {pill_border_top};
    border-left-color: {pill_border_left};
    border-right-color: {pill_border_right};
    border-bottom-color: {pill_border_bottom};
    border-radius: 26px;
    padding: 14px;
    box-shadow: {glass_shadow};
}}

.{scope} button.idock-calendar-today-btn {{
    font-size: 11px;
    font-weight: 600;
    color: {popover_fg};
    background-color: transparent;
    background-image: {cc_glass_gradient};
    border: 1px solid {pill_border_right};
    border-radius: 999px;
    padding: 3px 10px;
    min-height: 0;
    box-shadow: {cc_glass_shadow};
    outline: none;
}}

.{scope} button.idock-calendar-today-btn:hover {{
    border-color: {pill_border_top};
}}

.{scope} button.idock-calendar-close-btn {{
    min-width: 28px;
    min-height: 28px;
    padding: 0;
    margin: 0;
    border-radius: 999px;
    background-color: transparent;
    background-image: {orb_gradient};
    background-clip: padding-box;
    border-style: solid;
    border-width: 1px;
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    color: {popover_fg};
    box-shadow: {orb_shadow};
    outline: none;
}}

.{scope} calendar.idock-calendar {{
    background: transparent;
    background-color: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    color: {popover_fg};
    font-family: "MesloLGLDZ Nerd Font Regular", "MesloLGLDZ Nerd Font", monospace;
    font-size: 12px;
}}

.{scope} calendar.idock-calendar > header {{
    background: transparent;
    background-image: none;
    border: none;
    border-bottom: 1px solid {divider};
    padding-bottom: 6px;
    margin-bottom: 4px;
    color: {popover_fg};
}}

.{scope} calendar.idock-calendar > header > button {{
    background: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    color: {popover_fg};
    border-radius: 999px;
    min-width: 24px;
    min-height: 24px;
}}

.{scope} calendar.idock-calendar > header > button:hover {{
    background-color: {item_hover};
}}

.{scope} calendar.idock-calendar > grid > label.day-name {{
    color: {disabled_fg};
    font-size: 10px;
    font-weight: 700;
}}

.{scope} calendar.idock-calendar > grid > label.day-number {{
    border-radius: 999px;
    padding: 4px;
    color: {popover_fg};
}}

.{scope} calendar.idock-calendar > grid > label.day-number.other-month {{
    color: {disabled_fg};
    opacity: 0.45;
}}

.{scope} calendar.idock-calendar > grid > label.day-number.today {{
    border: 1px solid {pill_border_top};
}}

.{scope} calendar.idock-calendar > grid > label.day-number:selected {{
    background-image: {pearl_gradient};
    color: {pearl_fg};
    font-weight: 700;
    box-shadow: {pearl_shadow};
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
    text-shadow: {action_shadow};
}}

.{scope} .idock-tray-count {{
    font-size: 11px;
    font-weight: 600;
    color: {popover_fg};
    background-image: {cc_glass_gradient};
    border: 1px solid {pill_border_right};
    border-radius: 999px;
    padding: 0 7px;
}}

.{scope} scrolledwindow.idock-tray-scroll,
.{scope} scrolledwindow.idock-tray-scroll > viewport {{
    background: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
}}

.{scope} .idock-tray-grid-pod {{
    background-color: {card_bg};
    background-image: {glass_gradient};
    background-clip: padding-box;
    border-style: solid;
    border-width: 1px;
    border-top-color: {pill_border_top};
    border-left-color: {pill_border_left};
    border-right-color: {pill_border_right};
    border-bottom-color: {pill_border_bottom};
    border-radius: 28px;
    padding: 12px 10px;
    box-shadow: {glass_shadow};
}}

.{scope} .idock-tray-grid,
.{scope} .idock-tray-grid > flowboxchild,
.{scope} .idock-tray-grid > flowboxchild:hover,
.{scope} .idock-tray-grid > flowboxchild:selected,
.{scope} .idock-tray-grid > flowboxchild:focus {{
    background: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    outline: none;
    padding: 0;
    margin: 0;
}}

.{scope} button.idock-tray-bubble {{
    min-width: 56px;
    min-height: 56px;
    padding: 0;
    margin: 0;
    border-radius: 999px;
    background-color: transparent;
    background-image: {orb_gradient};
    background-clip: padding-box;
    border-style: solid;
    border-width: 1px;
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    box-shadow: {orb_shadow};
    outline: none;
    transition: transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1);
}}

.{scope} .idock-tray-grid.compact button.idock-tray-bubble {{
    min-width: 50px;
    min-height: 50px;
}}

.{scope} button.idock-tray-bubble:hover {{
    background-color: transparent;
    background-image: {orb_gradient};
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    box-shadow: {orb_shadow};
    outline: none;
    transform: translateY(-2px) scale(1.06);
}}

.{scope} button.idock-tray-bubble:active {{
    background-color: transparent;
    background-image: {orb_gradient};
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    box-shadow: {orb_shadow};
    outline: none;
    transform: scale(0.93);
}}

.{scope} button.idock-tray-bubble:focus,
.{scope} button.idock-tray-bubble:focus-visible {{
    background-color: transparent;
    background-image: {orb_gradient};
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    box-shadow: {orb_shadow};
    outline: none;
}}

.{scope} .idock-tray-bubble-label {{
    font-size: 10px;
    font-weight: 600;
    color: {disabled_fg};
    text-shadow: {action_shadow};
}}

.{scope} button.idock-tray-back-btn {{
    min-width: 28px;
    min-height: 28px;
    padding: 0;
    margin: 0;
    border-radius: 999px;
    background-color: transparent;
    background-image: {orb_gradient};
    background-clip: padding-box;
    border-style: solid;
    border-width: 1px;
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    color: {popover_fg};
    font-size: 16px;
    font-weight: 600;
    box-shadow: {orb_shadow};
    outline: none;
    transition: transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1);
}}

.{scope} button.idock-tray-back-btn:hover {{
    background-color: transparent;
    background-image: {orb_gradient};
    border-top-color: {orb_border_top};
    border-left-color: {orb_border_left};
    border-right-color: {orb_border_right};
    border-bottom-color: {orb_border_bottom};
    box-shadow: {orb_shadow};
    transform: scale(1.06);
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

{launch_bounce_css}
{interaction_css}
.{scope} button.idock-tray-btn.has-attention,
.{scope} button.idock-tray-bubble.has-attention {{
    border-color: {dot_urgent};
}}
"#,
        scope = scope,
        drawer_bg = palette.drawer_bg,
        drawer_gradient = palette.drawer_gradient,
        drawer_pad_y = if layout.is_compact { 18 } else { 32 },
        drawer_pad_x = if layout.is_compact { 12 } else { 36 },
        outer_top = outer_top,
        outer_px = layout.outer_padding_x,
        margin_bottom = config.margin_bottom,
        pill_base_bg = pill_base_bg,
        pill_sheen = pill_sheen,
        pill_border_top = palette.pill_border_top,
        pill_border_left = palette.pill_border_left,
        pill_border_right = palette.pill_border_right,
        pill_border_bottom = palette.pill_border_bottom,
        glass_gradient = palette.glass_gradient,
        glass_shadow = palette.glass_shadow,
        orb_gradient = palette.orb_gradient,
        orb_border_top = palette.orb_border_top,
        orb_border_left = palette.orb_border_left,
        orb_border_right = palette.orb_border_right,
        orb_border_bottom = palette.orb_border_bottom,
        orb_shadow = palette.orb_shadow,
        cc_glass_gradient = palette.cc_glass_gradient,
        cc_glass_shadow = palette.cc_glass_shadow,
        pearl_gradient = palette.pearl_gradient,
        pearl_shadow = palette.pearl_shadow,
        pearl_fg = if is_dark { "#1f1e25" } else { "#ffffff" },
        radius = layout.corner_radius,
        py = layout.padding_y,
        px = layout.padding_x,
        bounce_room = bounce_room,
        btn_pad = layout.btn_padding,
        btn_min = layout.app_btn_content,
        dur = dur,
        dot_running = palette.dot_running,
        dot_focused = palette.dot_focused,
        dot_urgent = palette.dot_urgent,
        sep_mx = layout.sep_margin_x,
        divider = palette.divider,
        actions_ml = actions_margin_left,
        actions_mb = actions_margin_bottom,
        btn_size = layout.action_btn_size,
        action_fg = palette.action_fg,
        action_shadow = palette.action_shadow,
        destructive_gradient = palette.destructive_gradient,
        destructive_border = palette.destructive_border,
        close_hover_fg = palette.close_hover_fg,
        disabled_fg = palette.disabled_fg,
        trigger_width = layout.trigger_width,
        trigger_height = config.auto_hide_trigger_height,
        handle_width = layout.handle_width,
        handle_hover_width =
            (layout.handle_width + 20).min((layout.trigger_width - 8).max(layout.handle_width)),
        handle_height = layout.handle_height,
        handle_bg = handle_bg,
        handle_border = handle_border,
        handle_shadow = handle_shadow,
        menu_min_height = menu_min_height,
        popover_bg = palette.popover_bg,
        popover_fg = palette.popover_fg,
        card_bg = palette.card_bg,
        item_hover = palette.item_hover,
        launch_bounce_css = launch_bounce_css,
        interaction_css = interaction_css,
    )
}

struct Palette {
    glass_gradient: &'static str,
    orb_gradient: &'static str,
    cc_glass_gradient: &'static str,
    pill_border_top: &'static str,
    pill_border_left: &'static str,
    pill_border_right: &'static str,
    pill_border_bottom: &'static str,
    orb_border_top: &'static str,
    orb_border_left: &'static str,
    orb_border_right: &'static str,
    orb_border_bottom: &'static str,
    glass_shadow: &'static str,
    orb_shadow: &'static str,
    cc_glass_shadow: &'static str,
    pearl_gradient: &'static str,
    pearl_shadow: &'static str,
    divider: &'static str,
    item_hover: &'static str,
    dot_running: &'static str,
    dot_focused: &'static str,
    dot_urgent: &'static str,
    action_fg: &'static str,
    action_shadow: &'static str,
    destructive_gradient: &'static str,
    destructive_border: &'static str,
    close_hover_fg: &'static str,
    disabled_fg: &'static str,
    popover_bg: &'static str,
    popover_fg: &'static str,
    drawer_bg: &'static str,
    drawer_gradient: &'static str,
    card_bg: &'static str,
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
        assert!(dark.contains("rgba(31, 30, 37,"));
        assert!(dark.contains("linear-gradient(135deg,"));
        assert!(dark.contains("border-top-color:"));
        assert!(dark.contains("MesloLGLDZ Nerd Font Regular"));
        assert!(dark.contains(".idock-mon-0 .idock-stat-orb"));
        assert!(dark.contains(".idock-mon-0 button.idock-tray-date-btn"));
        assert!(dark.contains(".idock-mon-0 calendar.idock-calendar"));
        assert!(!dark.contains("progressbar.idock-stack-bar"));
        assert!(dark.contains("#ff6961"));
        assert!(light.contains(".idock-mon-1 .idock-pill"));
        assert!(light.contains("rgba(244, 246, 255,"));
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
        assert!(css.contains("border-radius: 999px;"));
        assert!(css.contains(".idock-mon-0 .idock-app-icon"));
        assert!(css.contains(".idock-mon-0 .idock-tray-grid-pod"));
        assert!(css.contains(".idock-mon-0 button.idock-tray-bubble"));
        assert!(css.contains(".idock-mon-0 button.idock-tray-back-btn"));
        assert!(!css.contains(".idock-drawer-icon-orb"));
        assert!(!css.contains(".idock-tray-icon-orb"));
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
        assert!(light_css.contains("background-color: rgba(245, 245, 250, 0.72);"));
        assert!(light_css.contains("background-image: linear-gradient(135deg,"));

        light_cfg.bg_color = Some("rgba(16, 24, 40, 0.85)".into());
        assert!(resolve_is_dark(&light_cfg, false));
        let dark_css = generate_css(&light_cfg, true, &layout, "idock-mon-0");
        assert!(dark_css.contains("background-color: rgba(16, 24, 40, 0.85);"));
        assert!(dark_css.contains("background-image: linear-gradient(135deg,"));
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

    #[test]
    fn applies_custom_auto_hide_handle_color() {
        let mut cfg = Config::default();
        let layout = compute_layout(&cfg, None, cfg.pinned.len());

        let default_css = generate_css(&cfg, true, &layout, "idock-mon-0");
        assert!(default_css.contains("background-color: rgba(255, 255, 255, 0.80);"));
        assert!(default_css.contains("inset 0 1px 0 rgba(255, 255, 255, 0.90)"));

        cfg.auto_hide_handle_color = Some("#ff6961cc".into());
        let custom_css = generate_css(&cfg, true, &layout, "idock-mon-0");
        assert!(custom_css.contains("background-color: rgba(255, 105, 97, 0.80);"));
        assert!(custom_css.contains("border: 1px solid rgba(255, 105, 97, 0.60);"));
        assert!(!custom_css.contains("inset 0 1px 0 rgba(255, 255, 255, 0.90)"));

        cfg.auto_hide_handle_color = Some("rgba(0, 0, 0, 0.0)".into());
        let clear_css = generate_css(&cfg, true, &layout, "idock-mon-0");
        assert!(clear_css.contains("background-color: rgba(0, 0, 0, 0.00);"));
        assert!(clear_css.contains("border: 1px solid transparent;"));
        assert!(clear_css.contains("box-shadow: none;"));
    }
}
