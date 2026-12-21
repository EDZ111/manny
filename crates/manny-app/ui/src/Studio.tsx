import {
  Background,
  Handle,
  MarkerType,
  Position,
  ReactFlow,
  ReactFlowProvider,
  useEdgesState,
  useNodesState,
  useReactFlow,
  type Edge,
  type Node,
  type NodeProps,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { useCallback, useEffect, useId, useMemo, useRef, useState, type DragEvent, type KeyboardEvent, type ReactNode } from "react";
import { architectureModel, saveArchitecture, type Layout, type Model, type ModelEdge, type ModelNode } from "./api";
import "./Studio.css";

// The architecture editor: palette, canvas and inspector over docs/architecture/model.json.
// The model is text an LLM or an agent may have written: it is only ever rendered as React text.

const KINDS = [
  ["user", "Person"],
  ["client", "Web / mobile app"],
  ["service", "Service"],
  ["database", "Database"],
  ["queue", "Queue"],
  ["storage", "Storage"],
  ["external", "External system"],
] as const;
const kindLabel = (kind: string) => KINDS.find(([k]) => k === kind)?.[1] ?? kind;
/** A kind this editor draws; anything else an LLM wrote is drawn as a service. */
const known = (kind: string) => (KINDS.some(([k]) => k === kind) ? kind : "service");

const ICONS: Record<string, ReactNode> = {
  user: <><circle cx="8" cy="5" r="2.5" /><path d="M3 14c0-2.8 2.2-5 5-5s5 2.2 5 5" /></>,
  client: <><rect x="2" y="3" width="12" height="8" rx="1.5" /><path d="M6 14h4M8 11v3" /></>,
  service: <><rect x="3" y="3" width="10" height="10" rx="2" /><path d="M6 6.5h4M6 9.5h4" /></>,
  database: <><ellipse cx="8" cy="4" rx="5" ry="2" /><path d="M3 4v8c0 1.1 2.2 2 5 2s5-.9 5-2V4M3 8c0 1.1 2.2 2 5 2s5-.9 5-2" /></>,
  queue: <><rect x="2" y="5" width="12" height="6" rx="1.5" /><path d="M6 5v6M10 5v6" /></>,
  storage: <path d="M2 5a1 1 0 0 1 1-1h3l1.5 1.5H13a1 1 0 0 1 1 1V12a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1z" />,
  external: <><circle cx="8" cy="8" r="6" /><path d="M2 8h12M8 2c2 2 2 10 0 12M8 2c-2 2-2 10 0 12" /></>,
  undo: <path d="M6 4 3 7l3 3M3 7h6.5a3.5 3.5 0 0 1 0 7H7" />,
  redo: <path d="m10 4 3 3-3 3M13 7H6.5a3.5 3.5 0 0 0 0 7H9" />,
  fit: <path d="M2 6V3h3M11 3h3v3M14 10v3h-3M5 13H2v-3" />,
  minus: <path d="M3 8h10" />,
  plus: <path d="M3 8h10M8 3v10" />,
  layout: <><rect x="1.5" y="6" width="4" height="4" rx="1" /><rect x="10.5" y="2" width="4" height="4" rx="1" /><rect x="10.5" y="10" width="4" height="4" rx="1" /><path d="M5.5 8h2.5M8 4v8M8 4h2.5M8 12h2.5" /></>,
  focus: <><circle cx="8" cy="8" r="5.5" /><circle cx="8" cy="8" r="1.5" /></>,
  panel: <><rect x="2" y="3" width="12" height="10" rx="1.5" /><path d="M6 3v10" /></>,
  close: <path d="m4 4 8 8M12 4l-8 8" />,
};
function Icon({ name }: { name: string }) {
  return (
    <svg className="icon" viewBox="0 0 16 16" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="1.4" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      {ICONS[name]}
    </svg>
  );
}

// Canvas geometry. Parts have a fixed size, so containers can be computed from positions alone.
const W = 200;
const H = 60;
const PAD = 16;
const HEAD = 30;
/** Room around the whole map; more at the bottom, where the toolbar floats. */
const FIT = { padding: { x: "32px", top: "24px", bottom: "72px" } } as const;

interface Doc { model: Model; layout: Layout }
interface Box { id: string; label: string; kind: "group" | "boundary"; parent?: string; x: number; y: number; w: number; h: number }
type Rect = Pick<Box, "x" | "y" | "w" | "h">;

const bKey = (boundary: string) => `#boundary:${boundary}`;
/** A group belongs to its parts' boundary, so the same name in two boundaries is two groups. */
const gKey = (n: ModelNode) => `#group:${n.boundary}/${n.group}`;
const parentOf = (n: ModelNode) => (n.group ? gKey(n) : n.boundary ? bKey(n.boundary) : undefined);
/** Ids can't hold control characters (the backend refuses them), so this is unambiguous. */
const eKey = (e: ModelEdge) => `${e.from}\n${e.to}`;
const at = (layout: Layout, id: string) => layout[id] ?? { x: 0, y: 0 };

/** Groups and boundaries with the smallest rectangle that holds their parts. */
function boxes({ model, layout }: Doc): Map<string, Box> {
  const grow = (into: Map<string, Box>, id: string, label: string, kind: Box["kind"], parent: string | undefined, r: Rect) => {
    const b = into.get(id);
    if (!b) return void into.set(id, { id, label, kind, parent, x: r.x, y: r.y, w: r.w, h: r.h }); // Not ...r: it may be a whole Box.
    const right = Math.max(b.x + b.w, r.x + r.w);
    const bottom = Math.max(b.y + b.h, r.y + r.h);
    b.x = Math.min(b.x, r.x);
    b.y = Math.min(b.y, r.y);
    b.w = right - b.x;
    b.h = bottom - b.y;
  };
  const inflate = (b: Box) => Object.assign(b, { x: b.x - PAD, y: b.y - HEAD - PAD, w: b.w + 2 * PAD, h: b.h + HEAD + 2 * PAD });
  const rect = (n: ModelNode): Rect => ({ ...at(layout, n.id), w: W, h: H });
  const groups = new Map<string, Box>();
  for (const n of model.nodes) if (n.group) grow(groups, gKey(n), n.group, "group", n.boundary ? bKey(n.boundary) : undefined, rect(n));
  groups.forEach(inflate);
  const out = new Map<string, Box>();
  for (const n of model.nodes) if (n.boundary) grow(out, bKey(n.boundary), n.boundary, "boundary", undefined, n.group ? groups.get(gKey(n))! : rect(n));
  out.forEach(inflate);
  // Boundaries first: React Flow wants a parent before its children.
  groups.forEach((g, id) => out.set(id, g));
  return out;
}

/** ELK's layered layout, left to right, with groups and boundaries as nested containers. */
async function smartLayout(model: Model): Promise<Layout> {
  // On the main thread (the bundled build), so the app needs no worker and no CSP exception.
  // shortcut: blocks the UI while it runs, which is milliseconds at the model's 200-part limit; move to elk-worker if models grow.
  const { default: ELK } = await import("elkjs/lib/elk.bundled.js");
  type ElkBox = { id: string; width?: number; height?: number; x?: number; y?: number; children?: ElkBox[]; layoutOptions?: Record<string, string> };
  // ELK reads spacing from each container, not from the root.
  const spacing = { "elk.layered.spacing.nodeNodeBetweenLayers": "90", "elk.spacing.nodeNode": "36", "elk.spacing.edgeNode": "24" };
  const inside = { ...spacing, "elk.padding": `[top=${HEAD + PAD},left=${PAD},bottom=${PAD},right=${PAD}]` };
  const root: ElkBox = { id: "#root", children: [] };
  const made = new Map<string, ElkBox>();
  const container = (id: string, parent: ElkBox) => {
    let c = made.get(id);
    if (!c) {
      c = { id, children: [], layoutOptions: inside };
      made.set(id, c);
      parent.children!.push(c);
    }
    return c;
  };
  for (const n of model.nodes) {
    let parent = root;
    if (n.boundary) parent = container(bKey(n.boundary), parent);
    if (n.group) parent = container(gKey(n), parent);
    parent.children!.push({ id: n.id, width: W, height: H });
  }
  const ids = new Set(model.nodes.map((n) => n.id));
  const out = await new ELK().layout({
    ...root,
    layoutOptions: {
      "elk.algorithm": "layered",
      "elk.direction": "RIGHT",
      "elk.hierarchyHandling": "INCLUDE_CHILDREN",
      ...spacing,
    },
    edges: model.edges
      .filter((e) => ids.has(e.from) && ids.has(e.to) && e.from !== e.to)
      .map((e, i) => ({ id: `e${i}`, sources: [e.from], targets: [e.to] })),
  });
  const layout: Layout = {};
  const walk = (b: ElkBox, ox: number, oy: number) => {
    for (const c of b.children ?? []) {
      const [x, y] = [ox + (c.x ?? 0), oy + (c.y ?? 0)];
      if (c.children) walk(c, x, y);
      else layout[c.id] = { x: Math.round(x), y: Math.round(y) };
    }
  };
  walk(out, 0, 0);
  return layout;
}

/** A free spot for `n` in its group or boundary: under the parts already there. None if it is the first. */
function under(n: ModelNode, model: Model, layout: Layout): { x: number; y: number } | undefined {
  const key = parentOf(n);
  const mates = model.nodes.filter((m) => m.id !== n.id && layout[m.id] && (key ? parentOf(m) === key || (m.boundary && bKey(m.boundary) === key) : true));
  if (!mates.length) return undefined;
  return { x: Math.min(...mates.map((m) => layout[m.id].x)), y: Math.max(...mates.map((m) => layout[m.id].y)) + H + 24 };
}

/** `layout` with a position for every part: ELK's when none has one, else new parts (an agent added them) go under their neighbours. */
async function placed(model: Model, layout: Layout): Promise<Layout> {
  const missing = model.nodes.filter((n) => !layout[n.id]);
  if (!missing.length) return layout;
  if (missing.length === model.nodes.length) return smartLayout(model);
  const next = { ...layout };
  for (const n of missing) next[n.id] = under(n, model, next) ?? under({ ...n, group: "", boundary: "" }, model, next) ?? { x: 0, y: 0 };
  return next;
}

/** Drift findings by part id. They read "part `id`: …" (see architecture::drift). */
function driftByPart(drift: string[]): Map<string, string[]> {
  const out = new Map<string, string[]>();
  for (const d of drift) {
    const id = /^part `([^`]+)`/.exec(d)?.[1];
    if (id) out.set(id, [...(out.get(id) ?? []), d]);
  }
  return out;
}

type PartData = { label: string; sub: string; kind: string; drift: number };
function PartNode({ data }: NodeProps<Node<PartData>>) {
  return (
    <div className={`part k-${data.kind}`}>
      <Handle type="target" position={Position.Left} />
      <span className="part-icon"><Icon name={data.kind} /></span>
      <span className="part-text">
        <strong>{data.label}</strong>
        <small>{data.sub}</small>
      </span>
      {data.drift > 0 && (
        <span className="part-drift" title={`${data.drift} difference${data.drift > 1 ? "s" : ""} between model and code`}>
          <span className="sr-only">Differs from the code</span>!
        </span>
      )}
      <Handle type="source" position={Position.Right} />
    </div>
  );
}
function BoxNode({ data }: NodeProps<Node<{ label: string; kind: string }>>) {
  return (
    <div className={`box ${data.kind}`}>
      <span>{data.label}</span>
    </div>
  );
}
const nodeTypes = { part: PartNode, box: BoxNode };

interface History { past: Doc[]; doc: Doc; future: Doc[]; tag: string }
interface Selection { nodes: string[]; edges: string[] }
const NONE: Selection = { nodes: [], edges: [] };

/** One side's architecture: `system` is editable, `current` (the imported code) is read-only. */
export default function Studio(props: { which: "system" | "current"; onBrainstorm: () => void }) {
  return (
    <ReactFlowProvider>
      <Editor {...props} />
    </ReactFlowProvider>
  );
}

function Editor({ which, onBrainstorm }: { which: "system" | "current"; onBrainstorm: () => void }) {
  const readOnly = which === "current";
  const rf = useReactFlow();
  const [hist, setHist] = useState<History | null>(null);
  const [saved, setSaved] = useState<Doc | null>(null);
  const [loaded, setLoaded] = useState(false);
  const [drift, setDrift] = useState<string[]>([]);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const [sel, setSel] = useState<Selection>(NONE);
  const [focus, setFocus] = useState(false);
  const [palette, setPalette] = useState(true);
  const [busy, setBusy] = useState(false);
  const [nodes, setNodes, onNodesChange] = useNodesState<Node>([]);
  const [edges, setEdges, onEdgesChange] = useEdgesState<Edge>([]);
  /** What to select once the next model reaches the canvas (a part or connection just made). */
  const select = useRef<string | null>(null);
  const canvas = useRef<HTMLDivElement>(null);
  const doc = hist?.doc ?? null;
  const dirty = doc !== saved;

  const start = useCallback((d: Doc) => {
    setHist({ past: [], doc: d, future: [], tag: "" });
    setSaved(d);
  }, []);
  useEffect(() => {
    let live = true;
    architectureModel(which)
      .then(async (v) => {
        const d = v.model && { model: v.model, layout: await placed(v.model, v.layout) };
        if (!live) return;
        if (d) start(d);
        setDrift(v.drift);
        setLoaded(true);
      })
      .catch((e) => live && (setNote({ ok: false, text: String(e) }), setLoaded(true)));
    return () => {
      live = false;
    };
  }, [which, start]);

  /** A new state of the model. Steps with the same tag (typing in one field) are one undo step. */
  const commit = (next: Doc, tag = "") => {
    setNote(null);
    setHist((h) => h && { past: tag && tag === h.tag ? h.past : [...h.past, h.doc].slice(-100), doc: next, future: [], tag });
  };
  const undo = () => setHist((h) => (h && h.past.length ? { past: h.past.slice(0, -1), doc: h.past[h.past.length - 1], future: [h.doc, ...h.future], tag: "" } : h));
  const redo = () => setHist((h) => (h && h.future.length ? { past: [...h.past, h.doc], doc: h.future[0], future: h.future.slice(1), tag: "" } : h));

  const geo = useMemo(() => (doc ? boxes(doc) : new Map<string, Box>()), [doc]);
  const partDrift = useMemo(() => driftByPart(drift), [drift]);

  // Focus: the selection and what it connects to stay lit, the rest dims.
  const lit = useMemo(() => {
    if (!focus || !doc || (!sel.nodes.length && !sel.edges.length)) return null;
    const picked = new Set(sel.nodes);
    const keep = new Set(sel.nodes);
    const keepEdges = new Set(sel.edges);
    for (const e of doc.model.edges) {
      if (picked.has(e.from) || picked.has(e.to)) keepEdges.add(eKey(e));
      if (keepEdges.has(eKey(e))) keep.add(e.from).add(e.to);
    }
    return { keep, keepEdges };
  }, [focus, sel, doc]);

  // The model drawn as React Flow nodes. React Flow keeps its own copy (selection, measured
  // sizes, a drag in progress); the model stays the source of truth and is redrawn on change.
  useEffect(() => {
    if (!doc) return;
    const want = select.current;
    select.current = null;
    const origin = (id?: string) => (id && geo.get(id)) || { x: 0, y: 0 };
    const next: Node[] = [];
    for (const b of geo.values()) {
      const o = origin(b.parent);
      next.push({
        id: b.id, type: "box", parentId: b.parent, position: { x: b.x - o.x, y: b.y - o.y }, width: b.w, height: b.h, measured: { width: b.w, height: b.h },
        data: { label: b.label, kind: b.kind }, deletable: false, connectable: false, ariaLabel: `${b.kind} ${b.label}`,
      });
    }
    const ids = new Set<string>();
    for (const n of doc.model.nodes) {
      if (ids.has(n.id)) continue; // A hand-edited model can repeat an id; Save reports it.
      ids.add(n.id);
      const parent = parentOf(n);
      const o = origin(parent);
      const p = at(doc.layout, n.id);
      next.push({
        id: n.id, type: "part", parentId: parent, position: { x: p.x - o.x, y: p.y - o.y }, width: W, height: H, measured: { width: W, height: H },
        className: lit && !lit.keep.has(n.id) ? "dim" : undefined, ariaLabel: `${kindLabel(n.kind)} ${n.label || n.id}`,
        data: { label: n.label || n.id, sub: n.tech || kindLabel(n.kind), kind: known(n.kind), drift: partDrift.get(n.id)?.length ?? 0 } satisfies PartData,
      });
    }
    setNodes((old) => {
      const was = new Map(old.map((n) => [n.id, n.selected]));
      return next.map((n) => ({ ...n, selected: want ? n.id === want : was.get(n.id) }));
    });
    const seen = new Set<string>();
    const nextEdges: Edge[] = [];
    for (const e of doc.model.edges) {
      const id = eKey(e);
      if (seen.has(id) || !ids.has(e.from) || !ids.has(e.to)) continue;
      seen.add(id);
      nextEdges.push({ id, source: e.from, target: e.to, label: e.label || undefined, markerEnd: { type: MarkerType.ArrowClosed }, className: lit && !lit.keepEdges.has(id) ? "dim" : undefined });
    }
    setEdges((old) => {
      const was = new Map(old.map((e) => [e.id, e.selected]));
      return nextEdges.map((e) => ({ ...e, selected: want ? e.id === want : was.get(e.id) }));
    });
  }, [doc, geo, lit, partDrift, setNodes, setEdges]);

  // Whole map in view once it is first drawn.
  const drawn = nodes.length > 0;
  useEffect(() => {
    if (drawn) requestAnimationFrame(() => rf.fitView(FIT));
  }, [drawn, rf]);

  if (!loaded) return <p className="muted">Loading the model…</p>;
  if (!doc) {
    return (
      <>
        {note && <p className="notice error" role="alert">{note.text}</p>}
        <div className="empty">
          {readOnly ? (
            <p>No model of the current system. In Brainstorm, import the project's code to map it.</p>
          ) : (
            <>
              <p>No architecture model yet. Apply a proposal in Brainstorm, or start an empty one here.</p>
              <div className="row">
                <button type="button" onClick={onBrainstorm}>Open Brainstorm</button>
                <button type="button" className="secondary" onClick={() => setHist({ past: [], doc: { model: { nodes: [], edges: [] }, layout: {} }, future: [], tag: "" })}>
                  Start an empty model
                </button>
              </div>
            </>
          )}
        </div>
      </>
    );
  }
  const { model, layout } = doc;

  const addPart = (kind: string, where?: { x: number; y: number }) => {
    let i = 1;
    while (model.nodes.some((n) => n.id === `${kind}-${i}`)) i++;
    const id = `${kind}-${i}`;
    const r = canvas.current?.getBoundingClientRect();
    const step = (model.nodes.length % 6) * 24; // Clicks in a row don't stack parts exactly.
    const p = where ?? rf.screenToFlowPosition({ x: (r?.left ?? 0) + (r?.width ?? 0) / 2 + step, y: (r?.top ?? 0) + (r?.height ?? 0) / 2 + step });
    select.current = id;
    commit({
      model: { ...model, nodes: [...model.nodes, { id, label: `New ${kindLabel(kind).toLowerCase()}`, kind, tech: "", group: "", boundary: "", description: "", code: [] }] },
      layout: { ...layout, [id]: { x: Math.round(p.x - W / 2), y: Math.round(p.y - H / 2) } },
    });
  };
  const patchPart = (id: string, patch: Partial<ModelNode>, field: string) =>
    commit({ model: { ...model, nodes: model.nodes.map((n) => (n.id === id ? { ...n, ...patch } : n)) }, layout }, `${id}/${field}`);
  /** Changes a part's group or boundary and puts it under the parts already there. */
  const movePart = (n: ModelNode, patch: Partial<ModelNode>) => {
    const next = { ...n, ...patch };
    // Joining a group that exists means joining it where it is: a group lies in one boundary.
    const others = model.nodes.filter((m) => m.id !== n.id && m.group === patch.group);
    if (patch.group && others.length && !others.some((m) => m.boundary === n.boundary)) next.boundary = others[0].boundary;
    const spot = (parentOf(next) && under(next, model, layout)) || at(layout, n.id);
    commit({ model: { ...model, nodes: model.nodes.map((m) => (m.id === n.id ? next : m)) }, layout: { ...layout, [n.id]: spot } });
  };
  const patchEdge = (e: ModelEdge, patch: Partial<ModelEdge>) => {
    const next = { ...e, ...patch };
    const moved = eKey(next) !== eKey(e);
    if (moved && (next.from === next.to || model.edges.some((x) => eKey(x) === eKey(next)))) {
      return setNote({ ok: false, text: next.from === next.to ? "A connection needs two different parts." : "Those two parts are already connected in that direction." });
    }
    if (moved) select.current = eKey(next);
    commit({ model: { ...model, edges: model.edges.map((x) => (x === e ? next : x)) }, layout }, moved ? "" : `${eKey(e)}/label`);
  };
  const remove = (parts: string[], links: string[]) => {
    const gone = new Set(parts);
    const cut = new Set(links);
    const next = {
      nodes: model.nodes.filter((n) => !gone.has(n.id)),
      edges: model.edges.filter((e) => !gone.has(e.from) && !gone.has(e.to) && !cut.has(eKey(e))),
    };
    if (next.nodes.length === model.nodes.length && next.edges.length === model.edges.length) return;
    commit({ model: next, layout: Object.fromEntries(Object.entries(layout).filter(([id]) => !gone.has(id))) });
  };
  const connect = (from: string | null, to: string | null) => {
    if (!from || !to || from === to || model.edges.some((e) => e.from === from && e.to === to)) return;
    select.current = eKey({ from, to, label: "" });
    commit({ model: { ...model, edges: [...model.edges, { from, to, label: "" }] }, layout });
  };
  /** Where the dragged parts and containers were dropped, as positions on the canvas. */
  const dropped = (moved: Node[]) => {
    const next = { ...layout };
    const origin = (d: Node) => (d.parentId && geo.get(d.parentId)) || { x: 0, y: 0 };
    for (const d of moved) {
      if (!geo.has(d.id)) next[d.id] = { x: Math.round(d.position.x + origin(d).x), y: Math.round(d.position.y + origin(d).y) };
    }
    // A container has no position of its own: moving it moves the parts inside.
    for (const d of moved) {
      const box = geo.get(d.id);
      if (!box) continue;
      const [dx, dy] = [d.position.x + origin(d).x - box.x, d.position.y + origin(d).y - box.y];
      for (const n of model.nodes) {
        if (parentOf(n) === box.id || (n.boundary && bKey(n.boundary) === box.id)) {
          const p = at(next, n.id);
          next[n.id] = { x: Math.round(p.x + dx), y: Math.round(p.y + dy) };
        }
      }
    }
    commit({ model, layout: next });
  };
  const tidy = async () => {
    setBusy(true);
    try {
      commit({ model, layout: await smartLayout(model) });
      requestAnimationFrame(() => rf.fitView({ ...FIT, duration: 300 }));
    } catch (e) {
      setNote({ ok: false, text: `Smart Layout failed: ${e}` });
    } finally {
      setBusy(false);
    }
  };
  const save = async () => {
    setBusy(true);
    try {
      // Blank lines are only there while someone types in the code paths box.
      const clean = { ...model, nodes: model.nodes.map((n) => ({ ...n, code: n.code.map((p) => p.trim()).filter(Boolean) })) };
      setDrift(await saveArchitecture(clean, layout));
      setSaved(doc);
      setNote({ ok: true, text: "Saved." });
    } catch (e) {
      setNote({ ok: false, text: String(e) });
    } finally {
      setBusy(false);
    }
  };
  const onKey = (e: KeyboardEvent) => {
    // Text fields keep their own undo.
    if (readOnly || !(e.metaKey || e.ctrlKey) || e.key.toLowerCase() !== "z" || (e.target as HTMLElement).closest("input, textarea, select")) return;
    e.preventDefault();
    if (e.shiftKey) redo();
    else undo();
  };
  const onDrop = (e: DragEvent) => {
    const kind = e.dataTransfer.getData("application/x-manny-kind");
    if (!kind || readOnly) return;
    e.preventDefault();
    addPart(kind, rf.screenToFlowPosition({ x: e.clientX, y: e.clientY }));
  };
  const show = (id: string) => {
    setNodes((ns) => ns.map((n) => ({ ...n, selected: n.id === id })));
    setEdges((es) => es.map((x) => ({ ...x, selected: false })));
    rf.fitView({ nodes: [{ id }], padding: "80px", duration: 300 });
  };

  const part = sel.nodes.length === 1 && !sel.edges.length ? model.nodes.find((n) => n.id === sel.nodes[0]) : undefined;
  const link = sel.edges.length === 1 && !sel.nodes.length ? model.edges.find((e) => eKey(e) === sel.edges[0]) : undefined;
  const containers = [...geo.values()];
  const uniq = (xs: string[]) => [...new Set(xs.filter(Boolean))].sort();

  return (
    <div className="studio-wrap" onKeyDown={onKey}>
      <div className="row studio-bar">
        {readOnly ? (
          <span className="muted">Read-only: this is the code as it was imported.</span>
        ) : (
          <>
            <button type="button" onClick={save} disabled={!dirty || busy}>Save</button>
            <button type="button" className="secondary" onClick={() => saved && commit(saved)} disabled={!dirty || busy || !saved}>Discard</button>
            {dirty && <span className="studio-dirty" role="status">Unsaved changes</span>}
          </>
        )}
        {note && <span className={note.ok ? "muted" : "studio-error"} role={note.ok ? "status" : "alert"}>{note.text}</span>}
      </div>
      <div className={`studio${palette ? "" : " narrow"}`}>
        <aside className="studio-left" aria-label="Elements">
          <button type="button" className="tool" onClick={() => setPalette(!palette)} aria-expanded={palette} aria-label={palette ? "Hide the elements panel" : "Show the elements panel"} title={palette ? "Hide panel" : "Show panel"}>
            <Icon name="panel" />
          </button>
          {palette && (
            <>
              {!readOnly && (
                <>
                  <h4>Add</h4>
                  <ul>
                    {KINDS.map(([kind, label]) => (
                      <li key={kind}>
                        <button type="button" className={`pick k-${kind}`} draggable onDragStart={(e) => e.dataTransfer.setData("application/x-manny-kind", kind)} onClick={() => addPart(kind)} title="Click, or drag onto the canvas">
                          <span className="part-icon"><Icon name={kind} /></span>
                          {label}
                        </button>
                      </li>
                    ))}
                  </ul>
                </>
              )}
              {(["boundary", "group"] as const).map((kind) => {
                const list = containers.filter((b) => b.kind === kind);
                return (
                  <div key={kind}>
                    <h4>{kind === "boundary" ? "Boundaries" : "Groups"}</h4>
                    {list.length ? (
                      <ul>
                        {list.map((b) => (
                          <li key={b.id}>
                            <button type="button" className="pick" onClick={() => show(b.id)} title="Show on the canvas">{b.label}</button>
                          </li>
                        ))}
                      </ul>
                    ) : (
                      <p className="muted">None.{!readOnly && ` Set a part's ${kind} in the inspector.`}</p>
                    )}
                  </div>
                );
              })}
            </>
          )}
        </aside>
        <div className="studio-canvas" ref={canvas} onDrop={onDrop} onDragOver={(e) => e.preventDefault()}>
          <ReactFlow
            nodes={nodes}
            edges={edges}
            nodeTypes={nodeTypes}
            onNodesChange={onNodesChange}
            onEdgesChange={onEdgesChange}
            onSelectionChange={({ nodes: ns, edges: es }) => {
              // Containers can be selected (to drag them) but have nothing to inspect.
              const next = { nodes: ns.filter((n) => n.type === "part").map((n) => n.id), edges: es.map((e) => e.id) };
              setSel((s) => (s.nodes.join("\n") === next.nodes.join("\n") && s.edges.join("\n\n") === next.edges.join("\n\n") ? s : next));
            }}
            onNodeDragStop={(_, __, moved) => dropped(moved)}
            onConnect={(c) => connect(c.source, c.target)}
            onDelete={({ nodes: ns, edges: es }) => remove(ns.map((n) => n.id), es.map((e) => e.id))}
            isValidConnection={(c) => c.source !== c.target}
            nodesDraggable={!readOnly}
            nodesConnectable={!readOnly}
            deleteKeyCode={readOnly ? null : ["Backspace", "Delete"]}
            minZoom={0.1}
          >
            <Background gap={20} />
          </ReactFlow>
          {model.nodes.length === 0 && <p className="studio-hint muted">Empty model. Add a part from the panel on the left.</p>}
          <div className="studio-tools" role="toolbar" aria-label="Canvas">
            {!readOnly && (
              <>
                <button type="button" className="tool" onClick={undo} disabled={!hist?.past.length} aria-label="Undo" title="Undo"><Icon name="undo" /></button>
                <button type="button" className="tool" onClick={redo} disabled={!hist?.future.length} aria-label="Redo" title="Redo"><Icon name="redo" /></button>
                <span className="sep" />
              </>
            )}
            <button type="button" className="tool" onClick={() => rf.fitView({ ...FIT, duration: 300 })} title="Show the whole map"><Icon name="fit" /> Fit all</button>
            <button type="button" className="tool" onClick={() => rf.zoomOut()} aria-label="Zoom out" title="Zoom out"><Icon name="minus" /></button>
            <button type="button" className="tool" onClick={() => rf.zoomIn()} aria-label="Zoom in" title="Zoom in"><Icon name="plus" /></button>
            <span className="sep" />
            {!readOnly && (
              <button type="button" className="tool" onClick={tidy} disabled={busy || !model.nodes.length} title="Arrange every part automatically, left to right"><Icon name="layout" /> Smart Layout</button>
            )}
            <button type="button" className="tool" onClick={() => setFocus(!focus)} aria-pressed={focus} title="Dim everything the selection isn't connected to"><Icon name="focus" /> Focus</button>
          </div>
        </div>
        {(part || link) && (
          <aside className="studio-right" aria-label="Inspector">
            {part && (
              <PartForm
                key={part.id}
                part={part}
                readOnly={readOnly}
                groups={uniq(model.nodes.map((n) => n.group))}
                boundaries={uniq(model.nodes.map((n) => n.boundary))}
                drift={partDrift.get(part.id) ?? []}
                onPatch={(patch, field) => patchPart(part.id, patch, field)}
                onMove={(patch) => movePart(part, patch)}
                onDelete={() => remove([part.id], [])}
              />
            )}
            {link && <LinkForm link={link} parts={model.nodes} readOnly={readOnly} onPatch={(patch) => patchEdge(link, patch)} onDelete={() => remove([], [eKey(link)])} />}
          </aside>
        )}
      </div>
      {drift.length > 0 && (
        <>
          <h3>Model and code differ</h3>
          <ul className="studio-drift">
            {drift.map((d) => (
              <li key={d}>{d}</li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

/** A text field that reports its value when left or on Enter, so half-typed names don't become containers. */
function Settled({ id, value, list, disabled, onSettle }: { id: string; value: string; list: string; disabled: boolean; onSettle: (v: string) => void }) {
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  const settle = () => text.trim() !== value && onSettle(text.trim());
  return <input id={id} list={list} value={text} disabled={disabled} maxLength={120} onChange={(e) => setText(e.target.value)} onBlur={settle} onKeyDown={(e) => e.key === "Enter" && settle()} />;
}

function PartForm({ part, readOnly, groups, boundaries, drift, onPatch, onMove, onDelete }: {
  part: ModelNode;
  readOnly: boolean;
  groups: string[];
  boundaries: string[];
  drift: string[];
  onPatch: (patch: Partial<ModelNode>, field: string) => void;
  onMove: (patch: Partial<ModelNode>) => void;
  onDelete: () => void;
}) {
  const id = useId();
  return (
    <form className="inspector" onSubmit={(e) => e.preventDefault()}>
      <h4>Part <code>{part.id}</code></h4>
      <label htmlFor={`${id}l`}>Label</label>
      <input id={`${id}l`} value={part.label} disabled={readOnly} maxLength={120} onChange={(e) => onPatch({ label: e.target.value }, "label")} />
      <label htmlFor={`${id}k`}>Kind</label>
      <select id={`${id}k`} value={part.kind} disabled={readOnly} onChange={(e) => onPatch({ kind: e.target.value }, "kind")}>
        {!KINDS.some(([k]) => k === part.kind) && <option value={part.kind}>{part.kind || "(none)"}</option>}
        {KINDS.map(([k, label]) => (
          <option key={k} value={k}>{label}</option>
        ))}
      </select>
      <label htmlFor={`${id}t`}>Technology</label>
      <input id={`${id}t`} value={part.tech} disabled={readOnly} maxLength={120} placeholder="e.g. PostgreSQL 16" onChange={(e) => onPatch({ tech: e.target.value }, "tech")} />
      <label htmlFor={`${id}g`}>Group</label>
      <Settled id={`${id}g`} list={`${id}gs`} value={part.group} disabled={readOnly} onSettle={(group) => onMove({ group })} />
      <datalist id={`${id}gs`}>{groups.map((g) => <option key={g} value={g} />)}</datalist>
      <label htmlFor={`${id}b`}>Boundary</label>
      <Settled id={`${id}b`} list={`${id}bs`} value={part.boundary} disabled={readOnly} onSettle={(boundary) => onMove({ boundary })} />
      <datalist id={`${id}bs`}>{boundaries.map((b) => <option key={b} value={b} />)}</datalist>
      <label htmlFor={`${id}d`}>Description</label>
      <textarea id={`${id}d`} rows={3} value={part.description} disabled={readOnly} maxLength={600} onChange={(e) => onPatch({ description: e.target.value }, "description")} />
      <label htmlFor={`${id}c`}>Code paths <span className="muted">one per line, from the project root</span></label>
      <textarea id={`${id}c`} rows={3} className="mono" spellCheck={false} value={part.code.join("\n")} disabled={readOnly} onChange={(e) => onPatch({ code: e.target.value.split("\n") }, "code")} />
      {drift.length > 0 && (
        <div className="inspector-drift">
          <strong>Differs from the code</strong>
          <ul>
            {drift.map((d) => (
              <li key={d}>{d.replace(/^part `[^`]+`: /, "")}</li>
            ))}
          </ul>
        </div>
      )}
      {!readOnly && <button type="button" className="secondary danger" onClick={onDelete}>Delete part</button>}
    </form>
  );
}

function LinkForm({ link, parts, readOnly, onPatch, onDelete }: { link: ModelEdge; parts: ModelNode[]; readOnly: boolean; onPatch: (patch: Partial<ModelEdge>) => void; onDelete: () => void }) {
  const id = useId();
  const options = parts.map((p) => (
    <option key={p.id} value={p.id}>{p.label || p.id}</option>
  ));
  return (
    <form className="inspector" onSubmit={(e) => e.preventDefault()}>
      <h4>Connection</h4>
      <label htmlFor={`${id}l`}>Label</label>
      <input id={`${id}l`} value={link.label} disabled={readOnly} maxLength={120} placeholder="e.g. REST, publishes orders" onChange={(e) => onPatch({ label: e.target.value })} />
      <label htmlFor={`${id}f`}>From</label>
      <select id={`${id}f`} value={link.from} disabled={readOnly} onChange={(e) => onPatch({ from: e.target.value })}>{options}</select>
      <label htmlFor={`${id}t`}>To</label>
      <select id={`${id}t`} value={link.to} disabled={readOnly} onChange={(e) => onPatch({ to: e.target.value })}>{options}</select>
      {!readOnly && <button type="button" className="secondary danger" onClick={onDelete}>Delete connection</button>}
    </form>
  );
}
