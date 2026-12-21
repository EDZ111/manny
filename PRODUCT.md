# Product

<!-- impeccable:product-schema 1 -->

## Platform

web (React UI inside a Tauri v2 desktop window; minimum window 820 x 560)

## Users

Less technical builders who make software with AI coding agents (Claude, Codex, Gemini). They need plain language and guidance through each step, and should not have to know what a glob, a hook or a lockfile is to use the app. Confirmed by the owner, 2026-12-21.

## Product Purpose

manny takes a project from idea to agent-built code and keeps the agents inside the rules. It works when the person always knows where the project stands and what to do next.

## Positioning

One set of rules in `manny.toml` is compiled into each agent's own config, and a hook checks agents' edits and commands against the enforced part.

## Operating Context

The journey: create a project, choose which global settings it takes, write or import the brief, brainstorm with an LLM, see the system and database diagrams, then follow what agents do and chat with manny to understand or fix it. An existing project opens on this journey, with the next step clear (confirmed 2026-12-21).

## Capabilities and Constraints

- All existing features stay: brief, brainstorm, diagrams, health and setup checks, agent files and rules, activity, ask manny, library, architectures, settings.
- Advisory rules are only text an agent may ignore. Enforced rules are checked by the hook. The shell guard is best effort; never claim it prevents shell writes.
- The UI sends project and rule ids, never filesystem paths it made up.
- Nothing an LLM proposes is saved until the user approves it.
- `assets/dashboard.css` also styles the HTML report from `manny ui --export`.

## Brand Commitments

The name is manny, lowercase. The mascot is a manatee in a chef's hat (`assets/mascot.png`).

## Accessibility

Open decision: no target level confirmed. Status must never be shown by color alone.
