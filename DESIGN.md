# Design

The manny desktop app and its HTML report. Tokens and components live in `assets/dashboard.css`; the diagram editor's are in `crates/manny-app/ui/src/Studio.css`.

- **Idea:** friendly cards on neutral gray. The screen leads with the one next step, in plain words.
- **Color:** grays carry everything. Violet (`--accent`) appears only on things you can press. `--strong` marks the current step and the current sub-tab. Green, amber and red carry status only, always with words.
- **Dark mode:** follows the system and only remaps tokens.
- **Type:** Nunito, bundled in `ui/src/fonts` because the CSP blocks remote fonts. Monospace is for code, paths and commands. The HTML report falls back to the system font.
- **Shape:** cards 22px radius, controls 10 to 16px, no shadows.
- **Buttons:** one `.primary` per task; the rest are outlined or `.link`.
- **Words:** say what happened and what to do. Prefer "Guidance" to "advisory" and "Protect file" to "protect path". Describe command blocking as best effort.
