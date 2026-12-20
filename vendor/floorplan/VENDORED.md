# floorplan (vendored)

The diagram engine behind manny's Diagrams tab: https://github.com/haydenschmitty/floorplan
at commit `94f81b463b7617e06d873ac71323ce71644c8399`, MIT licensed (see LICENSE, Copyright (c) 2026 Hayden Smith).

Copied unchanged from `skills/floorplan/`: `scripts/`, `assets/` and three of its
`references/` (fed to the agent that drafts the blueprint). Bundled third-party code keeps its
own licenses: `assets/vendor/elkjs-LICENSE.md` (elkjs, EPL-2.0) and the font licenses in
`assets/vendor/fonts/`.

manny runs `node scripts/plan.mjs <project>` then `node scripts/build.mjs <project>`
(Node 18+), which write `<project>/floorplan/index.html`.

To update: copy the same folders from a newer commit and change the hash above.
