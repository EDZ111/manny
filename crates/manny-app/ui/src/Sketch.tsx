import { Excalidraw, serializeAsJSON } from "@excalidraw/excalidraw";
import "@excalidraw/excalidraw/index.css";
import type { ExcalidrawImperativeAPI, ExcalidrawInitialDataState } from "@excalidraw/excalidraw/types";
import { useEffect, useRef, useState } from "react";
import { readDiagram, saveDiagram } from "./api";

/** A system map in Excalidraw: read-only until Edit, then Save writes the .excalidraw file. */
export default function Sketch({ which, version }: { which: "system" | "current"; version: number }) {
  const [data, setData] = useState<ExcalidrawInitialDataState | null>(null);
  const [editing, setEditing] = useState(false);
  const [note, setNote] = useState<{ ok: boolean; text: string } | null>(null);
  const [reload, setReload] = useState(0);
  const api = useRef<ExcalidrawImperativeAPI | null>(null);

  useEffect(() => {
    let live = true;
    readDiagram(which)
      .then((t) => live && setData(JSON.parse(t)))
      .catch((e) => live && setNote({ ok: false, text: String(e) }));
    return () => {
      live = false;
    };
  }, [which, version, reload]);

  const save = async () => {
    const a = api.current;
    if (!a) return;
    try {
      await saveDiagram(which, serializeAsJSON(a.getSceneElements(), a.getAppState(), a.getFiles(), "local"));
      setEditing(false);
      setNote({ ok: true, text: "Saved." });
    } catch (e) {
      setNote({ ok: false, text: String(e) });
    }
  };
  const cancel = () => {
    setEditing(false);
    setNote(null);
    setReload((n) => n + 1);
  };

  return (
    <>
      <div className="row">
        {editing ? (
          <>
            <button type="button" onClick={save}>
              Save
            </button>
            <button type="button" className="secondary" onClick={cancel}>
              Cancel
            </button>
          </>
        ) : (
          <button type="button" className="secondary" onClick={() => (setEditing(true), setNote(null))} disabled={!data}>
            Edit
          </button>
        )}
        {note && (
          <span className={note.ok ? "muted" : "notice error"} role={note.ok ? "status" : "alert"}>
            {note.text}
          </span>
        )}
      </div>
      <div className={editing ? "sketch editing" : "sketch"}>
        {data && (
          <Excalidraw
            key={`${version}-${reload}`}
            initialData={data}
            excalidrawAPI={(a) => {
              api.current = a;
              // Whole map in view; initialData's scrollToContent only centres it.
              setTimeout(() => a.scrollToContent(undefined, { fitToViewport: true, viewportZoomFactor: 0.9 }));
            }}
            viewModeEnabled={!editing}
            UIOptions={{ canvasActions: { loadScene: false, saveToActiveFile: false, toggleTheme: false, export: false } }}
          />
        )}
      </div>
    </>
  );
}
