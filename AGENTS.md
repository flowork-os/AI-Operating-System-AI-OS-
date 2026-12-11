# Desktop source of truth

- The supported desktop is Niri. Its visual layer is the Rust `flowork-desktop-hub` using `core/engine/flowork-desktop-hub/assets/tengah-desktop/manifest.json`.
- Preserve the alpha-based input region and redraw only when the hovered layer or network metrics change.
- `network_status.rs` is the only dynamic desktop plugin to retain; it reads local interface counters and connection state.
- Do not restore Cinnamon, Lapis widgets/cables, Flowork-OS or Flowork-Quantum-Glass themes, the old Python desktop, or the unified theme engine.
- GTK applications use the standard Adwaita theme. Desktop artwork changes belong in the canonical Tengah layer assets and their Rust renderer, not in another theme system.
- There is no separate desktop theme generator. The ISO builder must remove target `.themes` directories and must not copy host themes, dconf state, `flowork/theme.json`, or GTK CSS; package only the Adwaita defaults and Niri/Tengah desktop.
- The checked-in Plymouth splash is a separate static boot asset; it is not a desktop theme or a desktop builder.
