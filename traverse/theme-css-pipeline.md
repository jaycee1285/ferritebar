---
id: theme-css-pipeline
kind: service
authority:
  - gtk-theme-css
  - ferritebar-config
mutates:
  - gtk-display-style-provider
  - theme-contrast-report
observes:
  - gtk-4.0/settings.ini
  - gtk-4.0/gtk.css
  - /usr/share/themes/*/gtk-4.0/gtk.css
  - ~/.themes/*/gtk-4.0/gtk.css
  - ferritebar-config
persists_to:
  - theme-contrast-report.md
depends_on:
  - ferritebar-config
  - gtk-theme-files
staleness_risks:
  - theme-file-lookup-misses
  - css-provider-still-loaded-after-reload
  - unsupported-css-color-syntax
  - low-contrast-candidate-sets
entrypoints:
  - src/theme.rs
  - src/app.rs
---

# Theme CSS Pipeline

## Purpose
Extracts colors from the active GTK theme, scores menu foreground/background candidates for WCAG readability, overlays configured `[colors]` token overrides, and generates CSS that styles the bar and module widgets. The resulting CSS provider is registered globally on the active display and reused during config reloads. When launched with `--wcag`, it also writes a repo-local contrast report.

## Scope of Touch
Safe to edit when changing:
- color extraction heuristics
- contrast scoring and candidate selection
- generated CSS selectors
- font and icon theme handling

Risky to edit when changing:
- GTK theme compatibility
- CSS class contracts used by modules
- global display styling priority
- parsing of GTK color syntaxes

## Authority Notes
GTK theme files and `theme` config are authoritative inputs.
The generated CSS string is a derived projection for the current process only.
Menu color pairs are chosen from GTK-defined variables, not treated as a separate source of truth.
`[colors]` overrides are sparse and field-local: a single configured token wins only for that token, while every omitted token remains GTK-derived.
`theme-contrast-report.md` is diagnostic output only and is only written when `--wcag` is enabled.

## Design Conventions
- **Use measured popup surfaces.** Popup surfaces (`.tray-menu`, `.power-popover`, tooltips) should use the WCAG-scored `{menu_bg}` / `{menu_fg}` pair. Keep the background solid, not transparent, so the measured contrast is the contrast GTK actually renders.
- **Always set `font-family` on every text-bearing rule.** GTK4's default font (Cantarell on most systems) is *not* the configured bar font; CSS rules that omit `font-family` get the GTK default, which mismatches the bar visually. Apply `"{font}", sans-serif` (and `font-size: {font_size}px` for menu items, `{tooltip_font_size}px` for tooltips) to every selector that renders text.

## Specificity Gotchas
- **Tooltip text color**: GTK4 / Adwaita defaults set `color` on `tooltip > label`, so a `color:` rule on `tooltip` alone does not reach the label inside. The override must be repeated on `tooltip label` and on `.ferrite-tooltip` (the class applied to the custom Label widget by `modules::set_tooltip_text`).
- **Custom tooltip widget**: `set_tooltip_text` installs a `gtk::Label` with class `ferrite-tooltip` via `tooltip.set_custom(...)`. Both `tooltip label` (type-type, specificity 0,0,0,2) and `.ferrite-tooltip` (class, specificity 0,0,1,0) match it; the class wins. Keep both rules in sync to be safe across GTK / Adwaita revisions.

## Links
- [App Runtime](app-runtime.md)
- [Ferritebar Config](ferritebar-config.md)
- [Bar Shell Surface](bar-shell-surface.md)
- [Polling Status Modules](polling-status-modules.md)
