use crate::config::{Config, ThemeMode};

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

pub fn generate_css(config: &Config, is_dark: bool) -> String {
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
    let base_app_btn = config.icon_size + 8;
    let base_action_btn = (config.icon_size - 6).clamp(32, 60);
    let app_btn_min = if config.touch_mode {
        base_app_btn.max(config.touch_min_target)
    } else {
        base_app_btn
    };
    let action_btn_size = if config.touch_mode {
        base_action_btn.max(config.touch_min_target)
    } else {
        base_action_btn
    };
    let menu_min_height = if config.touch_mode { 40 } else { 28 };
    let handle_width = (config.auto_hide_trigger_width / 2).clamp(72, 180);
    let handle_height = (config.auto_hide_trigger_height / 2).clamp(4, 6);
    let radius = config.corner_radius;
    let px = config.padding_x;
    let py = config.padding_y;

    let palette = if is_dark {
        Palette {
            pill_border: "rgba(255, 255, 255, 0.16)",
            pill_inset: "rgba(255, 255, 255, 0.14)",
            pill_shadow: "rgba(0, 0, 0, 0.44)",
            divider: "rgba(255, 255, 255, 0.18)",
            item_hover: "rgba(255, 255, 255, 0.12)",
            item_focused: "rgba(255, 255, 255, 0.10)",
            dot_running: "rgba(255, 255, 255, 0.62)",
            dot_focused: "rgba(255, 255, 255, 0.96)",
            dot_urgent: "#ff9f0a",
            action_bg: "rgba(255, 255, 255, 0.12)",
            action_border: "rgba(255, 255, 255, 0.16)",
            action_fg: "rgba(255, 255, 255, 0.92)",
            action_hover_bg: "rgba(255, 255, 255, 0.22)",
            close_hover_bg: "rgba(255, 69, 58, 0.90)",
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
            item_hover: "rgba(18, 22, 32, 0.08)",
            item_focused: "rgba(18, 22, 32, 0.06)",
            dot_running: "rgba(24, 28, 38, 0.48)",
            dot_focused: "rgba(24, 28, 38, 0.92)",
            dot_urgent: "#ff9500",
            action_bg: "rgba(255, 255, 255, 0.56)",
            action_border: "rgba(18, 22, 32, 0.10)",
            action_fg: "rgba(24, 28, 38, 0.88)",
            action_hover_bg: "rgba(255, 255, 255, 0.86)",
            close_hover_bg: "rgba(255, 59, 48, 0.92)",
            close_hover_fg: "#ffffff",
            disabled_fg: "rgba(24, 28, 38, 0.30)",
            popover_bg: "rgba(250, 250, 252, 0.96)",
            popover_border: "rgba(18, 22, 32, 0.12)",
            popover_fg: "#1c1c1e",
            handle_bg: "rgba(24, 28, 38, 0.42)",
            handle_border: "rgba(255, 255, 255, 0.60)",
        }
    };

    format!(
        r#"
window.idock-window,
window.idock-window.background {{
    background: transparent;
    background-color: transparent;
    box-shadow: none;
    border: none;
}}

.idock-root {{
    background: transparent;
}}

.idock-outer {{
    padding: 16px 24px {margin_bottom}px 24px;
    background: transparent;
}}

.idock-pill {{
    background-image: linear-gradient(180deg, {pill_top}, {pill_bottom});
    border-radius: {radius}px;
    border: 1px solid {pill_border};
    box-shadow:
        inset 0 1px 0 0 {pill_inset},
        0 12px 30px -6px {pill_shadow},
        0 2px 8px -2px {pill_shadow};
    padding: {py}px {px}px;
}}

.idock-app-slot {{
    padding: 0;
    margin: 0;
}}

button.idock-app-btn {{
    background: transparent;
    background-image: none;
    border: none;
    border-radius: 16px;
    box-shadow: none;
    padding: 6px;
    min-width: {btn_min}px;
    min-height: {btn_min}px;
    transition:
        transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1),
        background-color {dur}ms ease;
}}

button.idock-app-btn:hover {{
    background-color: {item_hover};
    transform: translateY(-4px) scale(1.12);
}}

button.idock-app-btn:active {{
    background-color: {item_hover};
    transform: translateY(-1px) scale(0.92);
}}

button.idock-app-btn.focused {{
    background-color: {item_focused};
}}

.idock-dot {{
    min-width: 5px;
    min-height: 4px;
    border-radius: 999px;
    background-color: transparent;
    margin-top: 3px;
    transition:
        min-width {dur}ms cubic-bezier(0.22, 1, 0.36, 1),
        background-color {dur}ms ease;
}}

.idock-dot.running {{
    background-color: {dot_running};
}}

.idock-dot.focused {{
    min-width: 14px;
    background-color: {dot_focused};
}}

.idock-dot.urgent {{
    min-width: 8px;
    background-color: {dot_urgent};
}}

.idock-separator {{
    background-color: {divider};
    min-width: 1px;
    margin: 8px 6px 10px 6px;
    border-radius: 1px;
}}

.idock-actions-box {{
    margin-left: 2px;
    margin-bottom: 6px;
}}

button.idock-action-btn {{
    min-width: {btn_size}px;
    min-height: {btn_size}px;
    padding: 0;
    border-radius: 999px;
    background-color: {action_bg};
    background-image: none;
    border: 1px solid {action_border};
    color: {action_fg};
    box-shadow: 0 2px 6px rgba(0, 0, 0, 0.10);
    transition:
        transform {dur}ms cubic-bezier(0.22, 1, 0.36, 1),
        background-color {dur}ms ease,
        color {dur}ms ease,
        border-color {dur}ms ease;
}}

button.idock-action-btn:hover {{
    background-color: {action_hover_bg};
    transform: translateY(-2px) scale(1.07);
}}

button.idock-action-btn:active {{
    transform: scale(0.91);
}}

button.idock-close-btn:hover,
button.idock-close-btn:active {{
    background-color: {close_hover_bg};
    border-color: {close_hover_bg};
    color: {close_hover_fg};
}}

button.idock-action-btn:disabled {{
    color: {disabled_fg};
    opacity: 0.65;
    transform: none;
}}

.idock-reveal-strip {{
    min-width: {trigger_width}px;
    min-height: {trigger_height}px;
    background-color: transparent;
}}

.idock-reveal-handle {{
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

.idock-reveal-strip:hover .idock-reveal-handle {{
    min-width: {handle_hover_width}px;
}}

popover.idock-popover > contents {{
    background-color: {popover_bg};
    color: {popover_fg};
    border: 1px solid {popover_border};
    border-radius: 16px;
    padding: 6px;
    box-shadow: 0 12px 28px rgba(0, 0, 0, 0.30);
}}

popover.idock-popover button.idock-menu-item {{
    background: transparent;
    background-image: none;
    border: none;
    box-shadow: none;
    border-radius: 10px;
    min-height: {menu_min_height}px;
    padding: 8px 14px;
    color: {popover_fg};
}}

popover.idock-popover button.idock-menu-item:hover,
popover.idock-popover button.idock-menu-item:active {{
    background-color: {item_hover};
}}

popover.idock-popover button.idock-menu-item.destructive:hover,
popover.idock-popover button.idock-menu-item.destructive:active {{
    background-color: {close_hover_bg};
    color: {close_hover_fg};
}}

tooltip.background {{
    background-color: {popover_bg};
    color: {popover_fg};
    border: 1px solid {popover_border};
    border-radius: 10px;
    padding: 4px 10px;
}}
"#,
        margin_bottom = config.margin_bottom,
        pill_top = pill_top,
        pill_bottom = pill_bottom,
        radius = radius,
        pill_border = palette.pill_border,
        pill_inset = palette.pill_inset,
        pill_shadow = palette.pill_shadow,
        py = py,
        px = px,
        btn_min = app_btn_min,
        dur = dur,
        item_hover = palette.item_hover,
        item_focused = palette.item_focused,
        dot_running = palette.dot_running,
        dot_focused = palette.dot_focused,
        dot_urgent = palette.dot_urgent,
        divider = palette.divider,
        btn_size = action_btn_size,
        action_bg = palette.action_bg,
        action_border = palette.action_border,
        action_fg = palette.action_fg,
        action_hover_bg = palette.action_hover_bg,
        close_hover_bg = palette.close_hover_bg,
        close_hover_fg = palette.close_hover_fg,
        disabled_fg = palette.disabled_fg,
        trigger_width = config.auto_hide_trigger_width,
        trigger_height = config.auto_hide_trigger_height,
        handle_width = handle_width,
        handle_hover_width = (handle_width + 24).min(config.auto_hide_trigger_width - 12),
        handle_height = handle_height,
        handle_bg = palette.handle_bg,
        handle_border = palette.handle_border,
        menu_min_height = menu_min_height,
        popover_bg = palette.popover_bg,
        popover_border = palette.popover_border,
        popover_fg = palette.popover_fg,
    )
}

struct Palette {
    pill_border: &'static str,
    pill_inset: &'static str,
    pill_shadow: &'static str,
    divider: &'static str,
    item_hover: &'static str,
    item_focused: &'static str,
    dot_running: &'static str,
    dot_focused: &'static str,
    dot_urgent: &'static str,
    action_bg: &'static str,
    action_border: &'static str,
    action_fg: &'static str,
    action_hover_bg: &'static str,
    close_hover_bg: &'static str,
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
        let cfg = Config::default();
        let dark = generate_css(&cfg, true);
        let light = generate_css(&cfg, false);
        assert!(dark.contains(".idock-pill"));
        assert!(dark.contains(".idock-close-btn:hover"));
        assert!(dark.contains(".idock-reveal-handle"));
        assert!(light.contains("rgba(252, 252, 255"));
        assert_ne!(dark, light);
    }

    #[test]
    fn applies_custom_bg_color_and_auto_contrast() {
        let mut light_cfg = Config {
            bg_color: Some("#f5f5fa".into()),
            theme: ThemeMode::Auto,
            ..Default::default()
        };
        assert!(!resolve_is_dark(&light_cfg, true));
        let light_css = generate_css(&light_cfg, false);
        assert!(light_css.contains("background-image: linear-gradient(180deg, rgba(246, 246, 251"));

        light_cfg.bg_color = Some("rgba(16, 24, 40, 0.85)".into());
        assert!(resolve_is_dark(&light_cfg, false));
        let dark_css = generate_css(&light_cfg, true);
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
        let css = generate_css(&cfg, true);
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
