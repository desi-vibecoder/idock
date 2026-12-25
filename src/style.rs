use crate::config::{Config, ThemeMode};

pub fn resolve_is_dark(theme: ThemeMode, prefer_dark: bool) -> bool {
    match theme {
        ThemeMode::Dark => true,
        ThemeMode::Light => false,
        ThemeMode::Auto => prefer_dark,
    }
}

pub fn generate_css(config: &Config, is_dark: bool) -> String {
    let opacity = config.opacity.clamp(0.1, 1.0);
    let top_opacity = (opacity + 0.08).min(0.98);
    let bottom_opacity = (opacity - 0.04).max(0.08);
    let dur = config.animation_duration_ms;
    let btn_size = (config.icon_size - 6).clamp(30, 56);
    let radius = config.corner_radius;
    let px = config.padding_x;
    let py = config.padding_y;

    let palette = if is_dark {
        Palette {
            pill_top: format!("rgba(44, 44, 52, {top_opacity:.2})"),
            pill_bottom: format!("rgba(24, 24, 30, {bottom_opacity:.2})"),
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
        }
    } else {
        Palette {
            pill_top: format!("rgba(252, 252, 255, {top_opacity:.2})"),
            pill_bottom: format!("rgba(232, 234, 242, {bottom_opacity:.2})"),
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
    transform: translateY(-1px) scale(0.94);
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
    transform: scale(0.93);
}}

button.idock-close-btn:hover {{
    background-color: {close_hover_bg};
    border-color: {close_hover_bg};
    color: {close_hover_fg};
}}

button.idock-action-btn:disabled {{
    color: {disabled_fg};
    opacity: 0.65;
    transform: none;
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
    padding: 7px 12px;
    color: {popover_fg};
}}

popover.idock-popover button.idock-menu-item:hover {{
    background-color: {item_hover};
}}

popover.idock-popover button.idock-menu-item.destructive:hover {{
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
        pill_top = palette.pill_top,
        pill_bottom = palette.pill_bottom,
        radius = radius,
        pill_border = palette.pill_border,
        pill_inset = palette.pill_inset,
        pill_shadow = palette.pill_shadow,
        py = py,
        px = px,
        btn_min = config.icon_size + 8,
        dur = dur,
        item_hover = palette.item_hover,
        item_focused = palette.item_focused,
        dot_running = palette.dot_running,
        dot_focused = palette.dot_focused,
        dot_urgent = palette.dot_urgent,
        divider = palette.divider,
        btn_size = btn_size,
        action_bg = palette.action_bg,
        action_border = palette.action_border,
        action_fg = palette.action_fg,
        action_hover_bg = palette.action_hover_bg,
        close_hover_bg = palette.close_hover_bg,
        close_hover_fg = palette.close_hover_fg,
        disabled_fg = palette.disabled_fg,
        popover_bg = palette.popover_bg,
        popover_border = palette.popover_border,
        popover_fg = palette.popover_fg,
    )
}

struct Palette {
    pill_top: String,
    pill_bottom: String,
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
        assert!(light.contains("rgba(252, 252, 255"));
        assert_ne!(dark, light);
    }

    #[test]
    fn resolves_theme_mode() {
        assert!(resolve_is_dark(ThemeMode::Dark, false));
        assert!(!resolve_is_dark(ThemeMode::Light, true));
        assert!(resolve_is_dark(ThemeMode::Auto, true));
        assert!(!resolve_is_dark(ThemeMode::Auto, false));
    }
}
