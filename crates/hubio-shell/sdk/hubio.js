// SDK des apps Hubio, servi par le shell : hubio://sdk/hubio.js
//
//   import { clock, battery, threads, tool, list, text, format } from "hubio://sdk/hubio.js";
//
// Une app n'a pas d'accès direct au système. Tout passe par trois adresses,
// que le pont du shell relaie au cœur au nom de l'app, et que le cœur vérifie
// contre les droits accordés à l'app :
//
//   hubio://api/<outil>?params=<JSON>   un outil de fichiers (fs_list, fs_read…),
//                                       ou des données de l'app (storage.*, db.*,
//                                       index.*, widget.*, pulse.*)
//   hubio://system/status               batterie et réseau  (system:status:read)
//   hubio://system/threads              les threads          (task:*:read)
//
// Le SDK a trois parties :
//   1. des stores, au contrat des stores Svelte (subscribe(fn) → désabonner) ;
//   2. des composants sans style (« headless ») : ils posent le comportement
//      et le contenu, le style vient de hubio://sdk/hubio.css ou de l'app ;
//      and ready-made pieces (icons, ring, charts, days, toast) ;
//   3. des formats (heure, date, durée relative, taille).
//
// Les stores de données (battery, network, threads, tool) valent
// { loading, data, error } : l'app affiche ce qu'elle veut dans chaque cas.

import { ICONS } from "./icons.js";

// ---------------------------------------------------------------- Breadcrumb

let saidTrail = "";
/** What the app has open, and what else it could show: the breadcrumb of the
 *  home page says "Apps › Recipes › Lemon tart", with the menu of the others.
 *
 *    trail.set({ open: id, title, items: [{ id, title }], add: "New recipe" });
 *    trail.onPick((id, add) => …);   // id: null for the list; add: a new one
 *
 *  An app that opens one thing at a time needs no title bar of its own. */
export const trail = {
  set(now) {
    const text = JSON.stringify(now);
    if (text === saidTrail) return;
    saidTrail = text;
    fetch(`hubio://system/trail?now=${encodeURIComponent(text)}`).catch(() => {});
  },
  onPick(pick) {
    window.__hubioTrail = ({ id, add }) => pick(id ?? null, !!add);
  },
};

// ---------------------------------------------------------------- Stores

/** Store en lecture seule. `start(set)` est appelé au premier abonné ; ce
 *  qu'il rend est appelé quand le dernier se désabonne. */
export function readable(initial, start) {
  let value = initial;
  let stop = null;
  const subscribers = new Set();
  const set = (next) => {
    value = next;
    for (const fn of [...subscribers]) fn(value);
  };
  return {
    /** What it is worth now. */
    get() {
      return get(this);
    },
    subscribe(fn) {
      // Le premier abonné démarre le store avant d'être inscrit : il reçoit
      // une seule fois la valeur de départ.
      if (subscribers.size === 0 && start) stop = start(set) || null;
      subscribers.add(fn);
      fn(value);
      return () => {
        subscribers.delete(fn);
        if (subscribers.size === 0 && stop) {
          stop();
          stop = null;
        }
      };
    },
  };
}

/** Store modifiable par l'app. */
export function writable(initial) {
  let value = initial;
  const subscribers = new Set();
  const set = (next) => {
    value = next;
    for (const fn of [...subscribers]) fn(value);
  };
  return {
    subscribe(fn) {
      subscribers.add(fn);
      fn(value);
      return () => subscribers.delete(fn);
    },
    set,
    update: (fn) => set(fn(value)),
    /** What it is worth now. */
    get: () => value,
  };
}

/** Store calculé à partir d'un store ou d'une liste de stores. */
export function derived(stores, fn) {
  const many = Array.isArray(stores);
  const list = many ? stores : [stores];
  return readable(undefined, (set) => {
    const values = new Array(list.length);
    let ready = 0;
    const seen = new Array(list.length).fill(false);
    const unsubs = list.map((store, i) =>
      store.subscribe((v) => {
        values[i] = v;
        if (!seen[i]) {
          seen[i] = true;
          ready += 1;
        }
        if (ready === list.length) set(fn(many ? [...values] : values[0]));
      }),
    );
    return () => unsubs.forEach((u) => u());
  });
}

/** La valeur actuelle d'un store. */
export function get(store) {
  let value;
  store.subscribe((v) => (value = v))();
  return value;
}

// ------------------------------------------------------- Appels au cœur

async function request(url) {
  let answer;
  try {
    answer = await (await fetch(url, { cache: "no-store" })).json();
  } catch (e) {
    throw new Error(`Hubio unreachable (${e.message || e})`);
  }
  if (!answer.ok) throw new Error(answer.error || "unknown error");
  return answer.result;
}

/** Appelle un outil de fichiers ; rend son résultat JSON, ou lève une Error
 *  lisible (droit manquant, arguments invalides…). */
export function call(toolName, args = {}) {
  return request(`hubio://api/${encodeURIComponent(toolName)}?params=${encodeURIComponent(JSON.stringify(args))}`);
}

/** Lit un fichier texte entier (fs_read rend au plus 16 Kio par appel). */
export async function readText(path) {
  let content = "";
  let offset = 0;
  for (;;) {
    const part = await call("fs_read", { path, offset, limit: 16384 });
    content += part.content;
    if (part.next_offset == null) return content;
    offset = part.next_offset;
  }
}

// ------------------------------------------------ Données propres de l'app
//
// Gardées par le cœur, à part pour chaque app, hors du dossier personnel :
// réglages, état, index, données structurées. Les documents de
// l'utilisateur restent des fichiers (fs_*). Une copie par jour est gardée
// 7 jours ; l'utilisateur peut la restaurer ou tout effacer (Components).

/** Clé-valeur de l'app (droit storage:kv:readwrite). Valeurs JSON, 64 Kio
 *  chacune, 10 Mio en tout. */
export const storage = {
  /** La valeur de `key`, ou `fallback` si elle n'existe pas. */
  async get(key, fallback = null) {
    const r = await call("storage_get", { key });
    return r.found ? r.value : fallback;
  },
  /** Enregistre `value` (null efface la clé). */
  set(key, value) {
    return call("storage_set", { key, value });
  },
  delete(key) {
    return call("storage_delete", { key });
  },
  /** Les clés qui commencent par `prefix` ; avec `values`, [{ key, value }]. */
  async list(prefix = "", { values = false } = {}) {
    const r = await call("storage_list", { prefix, values });
    return values ? r.entries : r.keys;
  },
  /** { bytes, keys, quota } */
  usage() {
    return call("storage_usage", {});
  },
};

/** Ce que l'app donne à chercher dans tout l'OS (droit index:app:write) :
 *  ses propres choses (une recette, une tâche, un signet) sortent dans
 *  Super+K, sous le nom de l'app. Écrire seulement : une app ne cherche pas
 *  dans l'OS. 5000 choses au plus ; à redonner au lancement de l'app (`put`
 *  remplace), l'index de l'OS pouvant être refait. */
export const index = {
  /** Ajoute ou remplace la chose `key` : un titre court, et un texte
   *  cherchable (4000 octets gardés). */
  put(key, { title, text = "" }) {
    return call("index_put", { key, title, text });
  },
  remove(key) {
    return call("index_remove", { key });
  },
  /** Retire tout ce que l'app a donné. */
  clear() {
    return call("index_clear", {});
  },
};

/** Le widget de l'app (table [widget] de son hubio.toml) : une petite carte
 *  que le Home et la vue d'ensemble d'un hub montrent, dessinée par Hubio
 *  (des données, jamais du HTML). À redonner quand ce qu'elle montre change
 *  (une partie finie) et au lancement de l'app. Voir docs/widgets.md.
 *
 *    await widget.set({ title: "Last score", value: "8/10",
 *                       caption: "Quantum basics, 2 min",
 *                       items: [{ label: "Best", value: "9/10" }],
 *                       progress: 0.8 });
 */
export const widget = {
  set(card) {
    return call("widget_set", card);
  },
  clear() {
    return call("widget_clear", {});
  },
  /** Le repère qu'une ligne ou une brique du widget a demandé d'ouvrir
   *  (`item`), ou null : l'app s'ouvre alors dessus. */
  item() {
    return new URLSearchParams(location.search).get("item");
  },
};

/** L'ancien nom de `widget`. */
export const preview = widget;

/** Pulse, le centre vivant de la barre du haut : ce que l'app fait en ce
 *  moment (un minuteur, une musique, un téléchargement), dessiné par Hubio
 *  (du texte, jamais du HTML). Il faut la table [pulse] (label) et le droit
 *  "pulse:bar:show" dans le hubio.toml. Le cœur range l'activité parmi les
 *  autres (une question passe devant) ; l'utilisateur peut la mettre en
 *  sourdine (Settings › Pulse).
 *
 *    await pulse.set({ title: "Focus", value: "Thesis",
 *                      ends_at: Date.now() + 25 * 60_000,   // compte à rebours
 *                      controls: ["pause", "stop"] });
 *    pulse.onControl((control) => { if (control === "pause") pause(); });
 *    await pulse.done({ title: "Focus is over" });           // un message, 6 s
 *    await pulse.clear();                                     // fini
 *
 *  set : title ≤ 60 caractères, value ≤ 40, caption ≤ 80, progress de 0 à
 *  1, ends_at (ms, dans les 24 h : Hubio compte lui-même, inutile de
 *  redonner chaque seconde), playing (musique, vidéo : les barres bougent),
 *  controls parmi play, pause, previous, next, stop, open (3 au plus).
 *  Redonner set quand ce qui est montré change ; une mise à jour change la
 *  ligne sur place, sans nouvelle animation. L'activité s'éteint quand
 *  l'app se ferme. done : au plus un message toutes les 5 s. */
export const pulse = {
  set(activity) {
    // With `ends_at` Pulse counts down by itself: the time written as well
    // would show twice, and late.
    if (activity?.ends_at && /^\d{1,2}:\d{2}(:\d{2})?$/.test(String(activity.value ?? "").trim())) {
      const { value, ...rest } = activity;
      activity = rest;
    }
    return call("pulse_set", activity);
  },
  clear() {
    return call("pulse_clear", {});
  },
  done(message) {
    return call("pulse_done", message);
  },
  /** Appelle fn(control) pour chaque bouton pressé dans Pulse. Rend de
   *  quoi arrêter d'écouter. */
  onControl(fn, every = 600) {
    let stopped = false;
    let timer = null;
    const tick = async () => {
      if (stopped) return;
      let wait = every;
      try {
        const r = await call("pulse_controls", {});
        for (const p of r.pressed || []) fn(p.control);
      } catch {
        // L'app n'a pas (encore) de droit : on réessaie, moins souvent.
        wait = 5000;
      }
      if (!stopped) timer = setTimeout(tick, wait);
    };
    timer = setTimeout(tick, every);
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  },
};

/** The user's profile, read-only: the fields the app was allowed to read, one
 *  right per field ("profile:first_name:read", "profile:email:read"…). The
 *  user fills it in Settings › Profile, or tells Hubio. See docs/profil.md.
 *
 *    const { first_name, email } = await profile.get();   // null when empty
 *
 *  phone is "+33612345678", birth_date "1998-04-23", country "FR", language
 *  "fr" or "en-GB". Throws while no right is approved: the app must work
 *  without it. */
export const profile = {
  get() {
    return call("profile_get", {});
  },
};

/** Ce que l'utilisateur regarde dans l'app : quand il ouvre Hubio par-dessus
 *  (Super+K), une pastille le montre et ce contexte part avec sa demande
 *  (s'il ne la retire pas). Rien à déclarer dans le hubio.toml.
 *
 *    await context.set({ title: "March budget", path: "~/Documents/budget.csv",
 *                        selection: "Rent  1200" });
 *
 *  Tout est facultatif ; path est un fichier sous ~/ ; la sélection garde
 *  ses lignes, coupée à 8000 caractères. À redonner quand elle change. */
export const context = {
  set(ctx) {
    return call("context_set", ctx);
  },
  clear() {
    return call("context_clear", {});
  },
};

/** Store Svelte gardé dans le clé-valeur : vaut `initial` le temps de la
 *  lecture, puis la valeur gardée ; `set` enregistre. */
export function persisted(key, initial) {
  const store = writable(initial);
  let written = false;
  let known = false;
  const read = () =>
    storage.get(key, initial).then((v) => {
      known = true;
      if (!written) store.set(v);
    });
  const ready = read().catch(() => {});
  return {
    subscribe: store.subscribe,
    get: store.get,
    /** Resolved once the kept value is there. */
    ready,
    set(value) {
      written = true;
      store.set(value);
      return storage.set(key, value);
    },
    /** After the reading: a change made at once must not lose what is kept.
     *  If it could not be read, it is read again; fails if it still can't. */
    async update(fn) {
      await ready;
      if (!known && !written) await read();
      return this.set(fn(get(store)));
    },
  };
}

/** Base SQLite de l'app (droit storage:db:readwrite). Une instruction par
 *  appel, paramètres `?1`, `?2`… ; pas d'ATTACH ni de BEGIN (batch fait la
 *  transaction) ; FTS5 permis ; 200 Mio. */
export const db = {
  /** Lit : [{ colonne: valeur }] (1000 lignes au plus). */
  async query(sql, params = []) {
    const r = await call("db_query", { sql, params });
    return r.rows.map((row) => Object.fromEntries(r.columns.map((c, i) => [c, row[i]])));
  },
  /** Écrit : { changes, last_insert_id }. */
  exec(sql, params = []) {
    return call("db_exec", { sql, params });
  },
  /** Plusieurs instructions [{ sql, params }] dans une transaction : tout
   *  ou rien. */
  batch(statements) {
    return call("db_batch", { statements });
  },
  /** Migrations : `steps[i]` (tableau d'instructions SQL) amène le schéma de
   *  la version i à i + 1 (PRAGMA user_version). */
  async migrate(steps) {
    const [{ user_version: from }] = await this.query("PRAGMA user_version");
    for (let v = from; v < steps.length; v++) {
      await this.batch([...steps[v].map((sql) => ({ sql })), { sql: `PRAGMA user_version = ${v + 1}` }]);
    }
  },
};

/** Store de données rafraîchi toutes les `every` ms (0 : une seule fois).
 *  Vaut { loading, data, error } ; `.refresh()` relance la lecture. */
export function poll(load, every = 0) {
  let refresh = () => {};
  const store = readable({ loading: true, data: null, error: null }, (set) => {
    let alive = true;
    let last = { loading: true, data: null, error: null };
    const run = async () => {
      try {
        const data = await load();
        last = { loading: false, data, error: null };
      } catch (e) {
        last = { loading: false, data: last.data, error: e.message || String(e) };
      }
      if (alive) set(last);
    };
    refresh = run;
    run();
    const timer = every > 0 ? setInterval(run, every) : null;
    return () => {
      alive = false;
      if (timer) clearInterval(timer);
      refresh = () => {};
    };
  });
  return { subscribe: store.subscribe, refresh: () => refresh() };
}

/** Le résultat d'un outil, en store : tool("fs_list", { dir: "~/Downloads" }, { every: 10000 }). */
export function tool(toolName, args = {}, { every = 0 } = {}) {
  return poll(() => call(toolName, args), every);
}

/** L'heure, mise à jour chaque seconde (aucun droit). */
export const clock = readable(new Date(), (set) => {
  const timer = setInterval(() => set(new Date()), 1000);
  return () => clearInterval(timer);
});

const status = poll(() => request("hubio://system/status"), 30000);

/** Batterie : data = { percent, charging } ou null sans batterie (system:status:read). */
export const battery = derived(status, (s) => ({ ...s, data: s.data ? s.data.battery : null }));

/** Réseau : data = { kind: "wifi" | "ethernet" | "none", interface } (system:status:read). */
export const network = derived(status, (s) => ({ ...s, data: s.data ? s.data.network : null }));

/** Les threads : data = [{ id, description, agent, parent, state, suspended }] (task:*:read). */
export const threads = poll(() => request("hubio://system/threads"), 5000);

// ------------------------------------------------ Composants sans style

/** Crée un élément : h("li", { class: "x", onclick: f }, "texte", enfant). */
export function h(tag, props = {}, ...children) {
  const el = document.createElement(tag);
  for (const [key, value] of Object.entries(props || {})) {
    if (value == null || value === false) continue;
    if (key.startsWith("on") && typeof value === "function") {
      el.addEventListener(key.slice(2).toLowerCase(), value);
    } else if (key === "class") {
      el.className = value;
    } else if (key === "style" && typeof value === "object") {
      Object.assign(el.style, value);
    } else {
      el.setAttribute(key, value === true ? "" : value);
    }
  }
  for (const child of children.flat()) {
    if (child == null || child === false) continue;
    el.append(child instanceof Node ? child : document.createTextNode(String(child)));
  }
  return el;
}

const drawings = new Map();
let drawn = 0;

/** Any icon of Lucide (icon("flame")) or Phosphor (icon("ph:guitar",
 *  { weight: "duotone" })), as an element. Options: size in px (20), weight
 *  (regular, bold, fill, duotone; Phosphor only), color and second (the pale
 *  layer of a duotone), any CSS colour; without them the colour of the text
 *  around it. It follows the theme. */
export function icon(name, { size = 20, weight = "regular", color, second } = {}) {
  const box = h("span", { "aria-hidden": "true", style: { display: "inline-flex", flex: "none", width: `${size}px`, height: `${size}px` } });
  const ph = name.startsWith("ph:");
  const url = `hubio://theme/icons/${ph ? `ph/${weight}/${name.slice(3)}` : `lucide/${name}`}.svg`;
  if (!drawings.has(url)) {
    drawings.set(url, fetch(url).then((r) => (r.ok ? r.text() : Promise.reject(new Error(`no icon ${name}`)))));
  }
  // The engine draws an inline SVG outside the page's cascade: the colour is
  // read from the page and written in the drawing.
  const read = (css) => {
    box.style.color = css || "";
    return getComputedStyle(box).color;
  };
  const draw = (svg) => {
    let out = svg;
    if (second) out = out.replace('opacity="0.2"', `fill="${read(second)}"`);
    out = out.replaceAll("currentColor", read(color));
    box.innerHTML = out.replace("<svg", `<svg width="${size}" height="${size}" data-n="${++drawn}"`);
  };
  drawings.get(url).then((svg) => {
    const start = () => {
      draw(svg);
      const again = () => (box.isConnected ? draw(svg) : removeEventListener("hubio:look", again));
      addEventListener("hubio:look", again);
    };
    // Its colour is known once it is in the page.
    if (box.isConnected) start();
    else requestAnimationFrame(start);
  }, (e) => console.error(e.message));
  return box;
}

function element(target) {
  const el = typeof target === "string" ? document.querySelector(target) : target;
  if (!el) throw new Error(`element not found: ${target}`);
  return el;
}

/** Appelle render(valeur, el) à chaque changement du store ; rend le désabonnement. */
export function bind(target, store, render) {
  const el = element(target);
  return store.subscribe((value) => render(value, el));
}

/** Le texte d'un élément suit un store : text("#heure", clock, format.time). */
export function text(target, store, fmt = (v) => v) {
  return bind(target, store, (value, el) => {
    el.textContent = value == null ? "" : String(fmt(value));
  });
}

/** Une liste suit un store de tableau, ou un store de données { loading, data, error }.
 *  renderItem(item, index) rend un élément. Options : empty, loading (textes),
 *  pick(data) pour extraire le tableau (ex. d => d.entries). */
export function list(target, store, renderItem, { empty = "Nothing yet.", loading = "Loading…", pick = (d) => d } = {}) {
  return bind(target, store, (value, el) => {
    const state = value && typeof value === "object" && "loading" in value ? value : { loading: false, data: value, error: null };
    const items = state.data != null ? pick(state.data) || [] : [];
    el.replaceChildren();
    if (state.error && items.length === 0) {
      el.append(h("p", { class: "h-error", "data-state": "error" }, state.error));
    } else if (state.loading && items.length === 0) {
      el.append(h("p", { class: "h-muted", "data-state": "loading" }, loading));
    } else if (items.length === 0) {
      el.append(empty instanceof Node ? empty : h("p", { class: "h-muted", "data-state": "empty" }, empty));
    } else {
      items.forEach((item, i) => el.append(renderItem(item, i)));
    }
  });
}

/** Onglets : dans root, les [data-tab="x"] montrent le [data-panel="x"].
 *  Rend un store de l'onglet actif. */
export function tabs(target, initial) {
  const root = element(target);
  const buttons = [...root.querySelectorAll("[data-tab]")];
  const panels = [...root.querySelectorAll("[data-panel]")];
  const active = writable(initial || (buttons[0] && buttons[0].dataset.tab));
  buttons.forEach((b) => b.addEventListener("click", () => active.set(b.dataset.tab)));
  active.subscribe((name) => {
    buttons.forEach((b) => b.setAttribute("aria-selected", String(b.dataset.tab === name)));
    panels.forEach((p) => (p.hidden = p.dataset.panel !== name));
  });
  return active;
}

/** Un bouton qui montre ou cache une cible ; rend un store booléen. */
export function toggle(button, target, open = false) {
  const b = element(button);
  const t = element(target);
  const state = writable(open);
  b.addEventListener("click", () => state.update((v) => !v));
  state.subscribe((v) => {
    t.hidden = !v;
    b.setAttribute("aria-expanded", String(v));
  });
  return state;
}

/** Un champ de recherche en store : search("#q") vaut le texte saisi. */
export function search(input) {
  const el = element(input);
  const query = writable(el.value || "");
  el.addEventListener("input", () => query.set(el.value));
  return query;
}

/** Filtre un store de tableau (ou de données) par un store de texte, sur
 *  les champs donnés : filter(threads, search("#q"), ["description"]). */
export function filter(store, query, fields, pick = (d) => d) {
  return derived([store, query], ([value, q]) => {
    const state = value && typeof value === "object" && "loading" in value ? value : { loading: false, data: value, error: null };
    const items = state.data != null ? pick(state.data) || [] : [];
    const needle = String(q || "").trim().toLowerCase();
    const kept = needle ? items.filter((item) => fields.some((f) => String(item[f] ?? "").toLowerCase().includes(needle))) : items;
    return { ...state, data: kept };
  });
}

// ------------------------------------------------------- Ready-made pieces
//
// Drawn in Hubio's theme (hubio.css). Each one returns an element to append,
// like h().

const SVG = "http://www.w3.org/2000/svg";

/** A colour of the theme as it is now. The engine draws an SVG without the
 *  page's CSS: its colours are written on it, and again when the theme changes. */
function ink(tone) {
  const names = { text: "text", muted: "text-2", accent: "accent", ok: "ok", warn: "warn", danger: "danger", on: "on-light", track: "surface-strong" };
  return getComputedStyle(document.documentElement).getPropertyValue(`--hb-${names[tone] || "text"}`).trim() || "rgb(142, 150, 255)";
}
function svg(tag, attributes) {
  const el = document.createElementNS(SVG, tag);
  for (const [key, value] of Object.entries(attributes)) el.setAttribute(key, value);
  return el;
}
// Two drawings that are the same at the same time: the engine shows one of them
// only, so each has its number. A new number is a new image, blank for an
// instant: a drawing made again (a clock redraws its page every second) takes
// the number of one that has left the page.
const drawings = new Map();
function numbered(el, key) {
  const used = drawings.get(key) || drawings.set(key, []).get(key);
  const now = performance.now();
  let i = used.findIndex((u) => now - u.at > 200 && !u.el.isConnected);
  if (i < 0) i = used.length;
  used[i] = { el, at: now };
  el.dataset.n = i;
  return el;
}
const paint = (el) => el.setAttribute(el.dataset.paint, ink(el.dataset.tone));
function painted(el, attribute, tone) {
  el.dataset.paint = attribute;
  el.dataset.tone = tone;
  paint(el);
  return el;
}
new MutationObserver(() => document.querySelectorAll("[data-paint]").forEach(paint)).observe(document.documentElement, {
  attributes: true,
  attributeFilter: ["style"],
});

/** A Lucide icon: icon("flame", { size: 20, tone: "accent" }). Tones: text,
 *  muted, accent, ok, warn, danger. In a page: <i data-icon="flame"></i>. */
export function icon(name, { size = 18, tone } = {}) {
  let nodes = ICONS[name];
  if (!nodes) {
    const near = Object.keys(ICONS).find((k) => k.split("-").some((part) => String(name).split("-").includes(part)));
    console.warn(`no icon named ${name}${near ? `: ${near} is drawn instead` : ""}`);
    nodes = ICONS[near] || ICONS.circle;
  }
  const el = svg("svg", {
    viewBox: "0 0 24 24", width: size, height: size, fill: "none", "stroke-width": 1.75,
    "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true", class: "h-icon",
  });
  for (const [tag, attributes] of nodes) el.append(svg(tag, attributes));
  numbered(el, `${name} ${size} ${tone}`);
  painted(el, "stroke", tone || "text");
  if (!tone) {
    // Its place says the rest, once it has one.
    requestAnimationFrame(() => {
      const near = el.closest(".h-primary, .h-danger, .h-muted, .h-empty, .h-ok, .h-warn, .h-error");
      const is = (c) => near && near.classList.contains(c);
      painted(el, "stroke", is("h-primary") ? "on" : is("h-danger") || is("h-error") ? "danger" : is("h-ok") ? "ok" : is("h-warn") ? "warn" : near ? "muted" : "text");
    });
  }
  return el;
}

/** A round box to tick: check(done, (on) => …, { label }). */
export function check(on, onchange, { label = "Done" } = {}) {
  const el = h("button", { type: "button", class: "h-check", role: "checkbox", "aria-label": label, title: label });
  const show = () => {
    el.setAttribute("aria-checked", String(on));
    el.replaceChildren(...(on ? [icon("check", { size: 14, tone: "on" })] : []));
  };
  el.addEventListener("click", () => {
    on = !on;
    show();
    onchange?.(on);
  });
  show();
  return el;
}

/** What shows when there is nothing yet: empty("leaf", "No habits yet", "Add the first one above."). */
export function empty(name, title, hint, ...children) {
  return h("div", { class: "h-empty", "data-state": "empty" }, icon(name, { size: 28, tone: "muted" }), h("strong", {}, title), hint ? h("span", {}, hint) : null, ...children);
}

/** A ring that fills: ring(0.6, "3/5", { size: 96, caption: "today" }). */
export function ring(progress, label = "", { size = 96, caption = "", tone = "accent" } = {}) {
  const width = Math.max(6, size / 12);
  const r = (size - width) / 2;
  const around = 2 * Math.PI * r;
  const part = Math.min(1, Math.max(0, Number(progress) || 0));
  const circle = { cx: size / 2, cy: size / 2, r, fill: "none", "stroke-width": width };
  const el = svg("svg", { viewBox: `0 0 ${size} ${size}`, width: size, height: size, "aria-hidden": "true" });
  numbered(el, `ring ${size}`);
  el.append(painted(svg("circle", circle), "stroke", "track"));
  if (part > 0)
    el.append(painted(svg("circle", { ...circle, "stroke-linecap": "round", "stroke-dasharray": `${around * part} ${around}`, transform: `rotate(-90 ${size / 2} ${size / 2})` }), "stroke", tone));
  return h("div", { class: "h-ring", style: { width: `${size}px`, height: `${size}px` } }, el, h("div", { class: "h-ring-label" }, h("strong", {}, label), caption ? h("span", {}, caption) : null));
}

const points = (data) => data.map((p) => (typeof p === "number" ? { value: p } : p)).map((p) => ({ label: "", ...p, value: Number(p.value) || 0 }));

/** Bars: bars([{ label: "Mon", value: 4 }], { format: (v) => `${v} km`, height: 140 }). `on: true` marks one. */
export function bars(data, { format: say = String, height = 140 } = {}) {
  const all = points(data);
  const top = Math.max(...all.map((p) => p.value), 0) || 1;
  const marked = all.some((p) => p.on);
  return h("div", { class: "h-bars", role: "img", "aria-label": all.map((p) => `${p.label} ${say(p.value)}`).join(", ") },
    all.map((p) => h("div", { class: "h-bars-one", title: `${p.label} ${say(p.value)}`.trim() },
      h("div", { class: "h-bars-room", style: { height: `${height}px` } },
        h("span", { class: "h-bars-value" }, p.value ? say(p.value) : ""),
        h("i", { class: !p.value || (marked && !p.on) ? "dim" : "", style: { height: `${Math.max(2, (p.value / top) * (height - 22))}px` } })),
      h("span", { class: "h-label" }, p.label))));
}

/** A line over time: line([{ label: "Jan", value: 3 }], { format, height: 160 }). */
export function line(data, { format: say = String, height = 160, tone = "accent" } = {}) {
  const all = points(data);
  const values = all.map((p) => p.value);
  const [least, most] = [Math.min(...values), Math.max(...values)];
  // From zero, unless that would flatten the line (a weight, a temperature).
  const low = least >= 0 && least < most / 2 ? 0 : least;
  const span = most - low || 1;
  const at = (p, i) => [all.length > 1 ? (i / (all.length - 1)) * 592 + 4 : 300, 8 + (1 - (p.value - low) / span) * (height - 16)];
  const path = all.map((p, i) => `${i ? "L" : "M"}${at(p, i).map((n) => n.toFixed(1)).join(" ")}`).join("");
  const el = svg("svg", { viewBox: `0 0 600 ${height}`, preserveAspectRatio: "none", width: "100%", height, "aria-hidden": "true" });
  numbered(el, "line");
  if (all.length) {
    el.append(painted(svg("path", { d: `${path}L${at(all[all.length - 1], all.length - 1)[0]} ${height}L${at(all[0], 0)[0]} ${height}Z`, "fill-opacity": 0.14 }), "fill", tone));
    el.append(painted(svg("path", { d: path, fill: "none", "stroke-width": 2.5, "stroke-linejoin": "round", "stroke-linecap": "round", "vector-effect": "non-scaling-stroke" }), "stroke", tone));
  }
  // Few labels: the first, the last, some between.
  const step = Math.max(1, Math.ceil(all.length / 7));
  return h("div", { class: "h-line", role: "img", "aria-label": all.map((p) => `${p.label} ${say(p.value)}`).join(", ") },
    h("div", { class: "h-line-room", style: { height: `${height}px` } }, el),
    h("div", { class: "h-line-labels" }, all.filter((_, i) => i % step === 0 || i === all.length - 1).map((p) => h("span", { class: "h-label" }, p.label))));
}

/** The last days as dots, today last: week(["2026-12-24"], { count: 7, onpick: (day, on) => … }). */
export function week(days, { count = 7, onpick } = {}) {
  const done = new Set(days);
  return h("div", { class: "h-week" }, lastDays(count).map((d) => {
    const on = done.has(d);
    const date = new Date(`${d}T12:00`);
    return h(onpick ? "button" : "span", {
      class: "h-day", type: onpick ? "button" : null, "data-on": on, "data-today": d === day(), title: format.date(date),
      "aria-pressed": onpick ? String(on) : null, onclick: onpick ? () => onpick(d, !on) : null,
    }, h("span", {}, DAYS[date.getDay()].slice(0, 1)), h("i", {}));
  }));
}

/** A form: Enter or its button gives the values of its named fields, then it
 *  is emptied and ready again. form("#add", ({ name }) => …). Give false to
 *  keep what was typed. */
export function form(target, onsubmit) {
  const el = element(target);
  const fields = () => [...el.querySelectorAll("input, select, textarea")];
  const send = async () => {
    const missing = fields().find((f) => f.required && !String(f.value).trim());
    if (missing) return missing.focus();
    const values = {};
    for (const f of fields()) {
      const key = f.name || f.id;
      if (!key || (f.type === "radio" && !f.checked)) continue;
      values[key] = f.type === "checkbox" ? f.checked : f.type === "number" ? (f.value === "" ? null : Number(f.value)) : f.value.trim();
    }
    try {
      if ((await onsubmit(values)) === false) return;
    } catch (e) {
      return void toast(e.message, { tone: "error" });
    }
    for (const f of fields()) if (/^(text|search|number|url|email|textarea)$/.test(f.type)) f.value = f.defaultValue;
    fields()[0]?.focus();
  };
  // `autofocus` does nothing by itself in the engine.
  fields().find((f) => f.autofocus)?.focus();
  if (el.tagName === "FORM") {
    el.addEventListener("submit", (e) => (e.preventDefault(), send()));
  } else {
    el.addEventListener("keydown", (e) => e.key === "Enter" && e.target.tagName === "INPUT" && (e.preventDefault(), send()));
    el.querySelector("button")?.addEventListener("click", send);
  }
}

let toasting = null;
/** A short message at the bottom, with what takes it back:
 *  toast("Habit deleted", { undo: () => habits.set(before) }). */
export function toast(message, { undo, tone = "", ms = undo ? 7000 : 3500 } = {}) {
  toasting?.remove();
  const el = h("div", { class: "h-toast", "data-tone": tone, role: "status" }, h("span", {}, message),
    undo ? h("button", { type: "button", class: "h-button", onclick: () => (el.remove(), undo()) }, "Undo") : null);
  toasting = el;
  document.body.append(el);
  setTimeout(() => el.remove(), ms);
}

// ------------------------------------------------------------------ Days
//
// A day is "2026-12-24", where the user is (toISOString gives the day of
// Greenwich: wrong for a part of the night).

const pad = (n) => String(n).padStart(2, "0");

/** The day of a date, today by default. */
export function day(d = new Date()) {
  d = new Date(d);
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
}
export function addDays(from, n) {
  const d = new Date(`${from}T12:00`);
  d.setDate(d.getDate() + n);
  return day(d);
}
/** The last `n` days, today last. */
export function lastDays(n, until = day()) {
  return Array.from({ length: n }, (_, i) => addDays(until, i + 1 - n));
}
/** Days in a row: { current, best }. Today not done yet keeps the current one. */
export function streak(days, today = day()) {
  const all = new Set(days);
  let current = 0;
  for (let d = all.has(today) ? today : addDays(today, -1); all.has(d); d = addDays(d, -1)) current += 1;
  let best = 0;
  for (const start of all) {
    if (all.has(addDays(start, -1))) continue;
    let n = 1;
    while (all.has(addDays(start, n))) n += 1;
    best = Math.max(best, n);
  }
  return { current, best };
}

// ---------------------------------------------------------------- Formats

const DAYS = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

export const format = {
  /** 14:05 (ou 14:05:09 avec seconds). */
  time(d, { seconds = false } = {}) {
    d = new Date(d);
    return `${pad(d.getHours())}:${pad(d.getMinutes())}${seconds ? ":" + pad(d.getSeconds()) : ""}`;
  },
  /** Thursday 10 December. */
  date(d) {
    d = new Date(d);
    return `${DAYS[d.getDay()]} ${d.getDate()} ${MONTHS[d.getMonth()]}`;
  },
  /** 5 min ago, in 2 h… */
  relative(d, now = Date.now()) {
    const s = Math.round((new Date(d).getTime() - now) / 1000);
    const a = Math.abs(s);
    const [n, unit] = a < 60 ? [a, "s"] : a < 3600 ? [Math.round(a / 60), "min"] : a < 86400 ? [Math.round(a / 3600), "h"] : [Math.round(a / 86400), "d"];
    if (a < 5) return "just now";
    return s < 0 ? `${n} ${unit} ago` : `in ${n} ${unit}`;
  },
  /** 1.2 MB. */
  bytes(n) {
    if (n == null) return "";
    const units = ["B", "KB", "MB", "GB", "TB"];
    let i = 0;
    while (n >= 1024 && i < units.length - 1) {
      n /= 1024;
      i += 1;
    }
    return `${i === 0 ? n : n.toFixed(1)} ${units[i]}`;
  },
  /** 42%. */
  percent(x) {
    return `${Math.round(x)}%`;
  },
  /** A thread's state, in English. */
  state(t) {
    if (t.state === "suspended") return t.suspended === "paused" ? "paused" : "needs you";
    return { running: "running", done: "resolved", cancelled: "stopped", failed: "failed" }[t.state] || t.state;
  },
};

// The icons written in the page: <i data-icon="flame" data-tone="accent"></i>.
for (const el of document.querySelectorAll("i[data-icon]"))
  el.replaceWith(icon(el.dataset.icon, { size: Number(el.dataset.size) || 18, tone: el.dataset.tone }));
