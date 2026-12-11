# Niri Desktop Layer Guidelines

Niri with the Rust `flowork-desktop-hub` is the only supported desktop design. Its canonical artwork and hover glows live in `core/engine/flowork-desktop-hub/assets/tengah-desktop/`, described by `manifest.json`.

- Do not recreate Cinnamon, Lapis widgets/cables, Flowork-OS or Flowork-Quantum-Glass themes, the old Python desktop, or the unified theme engine.
- Keep GTK applications on Adwaita; GTK styling is not the desktop artwork.
- There is no desktop theme-generation step. The ISO builder must not copy host `.themes`; it should package only the Niri renderer and canonical Tengah layers.
- Plymouth splash assets are separate static boot branding and do not define or generate the desktop.
- Do not draw a network status or bandwidth overlay on the desktop. Network settings remain available through the dock's network icon.
- Preserve alpha hit-testing and the artwork-shaped input region. Redraw only when a layer hover target changes.
- For visual changes, edit the canonical Tengah sprites/manifest and the Rust renderer; do not add an alternate renderer or theme registry.
