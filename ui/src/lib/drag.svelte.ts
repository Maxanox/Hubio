// Dragging something into a hub (docs/hubs.md, "Add a tab"): a result of
// Hubio's search (a note, a file, an app, an agent) dragged onto the hub in
// the breadcrumb, or onto the hub's Overview.
//
// Mouse events, not HTML drag and drop: Servo does not give the latter, and
// the targets are drawn by the same page anyway. A drag starts once the
// pointer has moved 6 px with the button down; the targets are found by
// their rectangle, so a target under Hubio's modal still answers. Escape
// cancels.

import type { HubMember } from "./hubs.js";

/** What is being dragged. */
export interface DragItem {
  member: HubMember;
  label: string;
  /** Files of the Files page: a folder there takes them. */
  paths?: string[];
}

/** Somewhere a thing can be dropped. */
export interface DropTarget {
  /** Its element (read at each move: it may come and go). */
  element: () => HTMLElement | null | undefined;
  /** Its name in the ghost ("+ Lisbon trip"). */
  label: () => string;
  /** False: it does not take this (already there…). */
  accepts: (item: DragItem) => boolean;
  /** What the ghost says before the label ("+" by default). */
  verb?: string;
  drop: (item: DragItem) => void;
}

/** Pixels to move before a press becomes a drag. */
const THRESHOLD = 6;

class Drag {
  /** The thing being dragged, or null. */
  item: DragItem | null = $state(null);
  x = $state(0);
  y = $state(0);
  /** The target under the pointer, by its id. */
  over: string | null = $state(null);
  /** Its label, for the ghost. */
  overLabel = $state("");
  overVerb = $state("+");

  #targets = new Map<string, DropTarget>();
  #press: { x: number; y: number; item: DragItem } | null = null;
  #endedAt = 0;

  /** Declares a target; returns what removes it. */
  register(id: string, target: DropTarget): () => void {
    this.#targets.set(id, target);
    return () => {
      if (this.#targets.get(id) === target) this.#targets.delete(id);
    };
  }

  /** The button went down on something draggable. */
  press(e: MouseEvent, item: DragItem) {
    if (e.button !== 0) return;
    this.#press = { x: e.clientX, y: e.clientY, item };
    window.addEventListener("mousemove", this.#move, true);
    window.addEventListener("mouseup", this.#up, true);
    window.addEventListener("keydown", this.#key, true);
  }

  /** A drag just ended: the click that follows it is not a click. */
  justEnded = () => Date.now() - this.#endedAt < 300;

  #move = (e: MouseEvent) => {
    const p = this.#press;
    if (!p) return;
    if (!this.item) {
      if (Math.hypot(e.clientX - p.x, e.clientY - p.y) < THRESHOLD) return;
      this.item = p.item;
      document.documentElement.classList.add("hb-dragging");
    }
    e.preventDefault();
    this.x = e.clientX;
    this.y = e.clientY;
    const hit = this.#hit(e.clientX, e.clientY);
    this.over = hit?.[0] ?? null;
    this.overLabel = hit?.[1].label() ?? "";
    this.overVerb = hit?.[1].verb ?? "+";
  };

  #up = (e: MouseEvent) => {
    const item = this.item;
    const hit = item ? this.#hit(e.clientX, e.clientY) : null;
    this.#end();
    if (item) {
      e.preventDefault();
      e.stopPropagation();
      hit?.[1].drop(item);
    }
  };

  #key = (e: KeyboardEvent) => {
    if (e.key !== "Escape" || !this.item) return;
    e.preventDefault();
    e.stopPropagation();
    this.#end();
  };

  #hit(x: number, y: number): [string, DropTarget] | null {
    const item = this.item;
    if (!item) return null;
    for (const [id, t] of this.#targets) {
      const el = t.element();
      if (!el) continue;
      const r = el.getBoundingClientRect();
      if (x >= r.left && x <= r.right && y >= r.top && y <= r.bottom && t.accepts(item)) return [id, t];
    }
    return null;
  }

  #end() {
    if (this.item) this.#endedAt = Date.now();
    this.#press = null;
    this.item = null;
    this.over = null;
    this.overLabel = "";
    document.documentElement.classList.remove("hb-dragging");
    window.removeEventListener("mousemove", this.#move, true);
    window.removeEventListener("mouseup", this.#up, true);
    window.removeEventListener("keydown", this.#key, true);
  }
}

export const drag = new Drag();
