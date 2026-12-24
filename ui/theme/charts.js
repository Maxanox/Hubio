// @ts-nocheck: a plain script, also served as is to the apps.
// Charts, the same everywhere: a sheet of Tables, an answer of Hubio, any app
// (hubio://theme/charts.js and charts.css). `drawChart` draws; `readChart` finds
// what a range of a sheet says (its names, its series), see docs/tables.md.
"use strict";

(() => {
  const MOST_ROWS = 2000;
  const MOST_SERIES = 8;
  const TOTAL = /^\s*(grand |sub)?-?total|^\s*(sum|average|mean|moyenne|somme)\b/i;

  /** Validated together on Hubio's panels, light then dark: always in this
   *  order, and a series keeps its colour when another is hidden. */
  const COLORS = {
    light: ["#257de0", "#f47230", "#00b894", "#f2a600", "#ee7fac", "#008a17", "#6a4ce2", "#ec4647"],
    dark: ["#338ced", "#e76624", "#00a888", "#d28e05", "#e24d8b", "#0aac23", "#9887ef", "#eb6263"],
  };

  /** The theme on screen. `data-theme` is only there once it was changed: until
   *  then the sheet of the shell has the right colours without a word. */
  let light = null;
  const isLight = () => (light ??= look());
  function look() {
    const [r = 0, g = 0, b = 0] = getComputedStyle(document.documentElement).getPropertyValue("--hb-bg").match(/\d+/g)?.map(Number) ?? [];
    return r + g + b > 384;
  }

  const isEmpty = (cell) => !cell || cell.v == null || cell.v === "";
  const isNumber = (cell) => cell?.t === "n" && typeof cell.n === "number";
  /** The filled cells around one, as far as a whole empty row or column. */
  function around(at, cellAt, last) {
    const p = { r1: at.r, c1: at.c, r2: at.r, c2: at.c };
    const filled = (r1, c1, r2, c2) => {
      for (let r = r1; r <= r2; r++) for (let c = c1; c <= c2; c++) if (!isEmpty(cellAt(r, c))) return true;
      return false;
    };
    for (let more = true; more; ) {
      more = false;
      if (p.r1 > 1 && filled(p.r1 - 1, p.c1, p.r1 - 1, p.c2)) more = !!p.r1--;
      if (p.r2 < last.r && filled(p.r2 + 1, p.c1, p.r2 + 1, p.c2)) more = !!p.r2++;
      if (p.c1 > 1 && filled(p.r1, p.c1 - 1, p.r2, p.c1 - 1)) more = !!p.c1--;
      if (p.c2 < last.c && filled(p.r1, p.c2 + 1, p.r2, p.c2 + 1)) more = !!p.c2++;
    }
    return p;
  }

  /**
   * What a range says (`cellAt` gives a cell with `date` when it shows one): { names, series: [{ name, values, texts, percent }],
   * along, time, total, cut }, or { why } when there is nothing to draw.
   */
  function readChart(p, cellAt, letter) {
    const columns = [];
    for (let c = p.c1; c <= p.c2; c++) columns.push(c);
    let rows = [];
    for (let r = p.r1; r <= p.r2; r++) if (columns.some((c) => !isEmpty(cellAt(r, c)))) rows.push(r);
    if (!rows.length) return { why: "These cells are empty." };

    // Its first row names the columns when it is no number and what is under is.
    const under = (c) => rows.slice(1).filter((r) => !isEmpty(cellAt(r, c)));
    const numeric = (c, all) => all.length > 0 && all.filter((r) => isNumber(cellAt(r, c))).length * 2 > all.length;
    const named = rows.length > 1 && columns.some((c) => numeric(c, under(c)) && !isEmpty(cellAt(rows[0], c)) && !isNumber(cellAt(rows[0], c)));
    const head = named ? rows[0] : null;
    if (named) rows = rows.slice(1);

    let measured = columns.filter((c) => numeric(c, rows.filter((r) => !isEmpty(cellAt(r, c)))));
    // The first column says what the others are of: names, dates, or a count
    // (1, 2, 3; 2024, 2025) that goes up by the same step.
    let along = null;
    const first = columns[0];
    const values = rows.map((r) => cellAt(r, first));
    if (!measured.includes(first)) along = values.some((v) => !isEmpty(v)) ? first : null;
    else if (measured.length > 1) {
      const step = values.length > 2 && values.every(isNumber) ? values[1].n - values[0].n : 0;
      const counts = step !== 0 && Number.isInteger(step) && values.every((v, i) => !i || v.n - values[i - 1].n === step);
      if (counts || values.filter((v) => v?.date).length * 2 > values.length) along = first;
    }
    // A date in the middle of a table is no amount.
    measured = measured.filter((c) => c !== along && !rows.some((r) => cellAt(r, c)?.date));
    if (!measured.length) return { why: "There is no number in these cells." };

    // A total is not one more of what it adds up.
    let total = false;
    if (along !== null)
      rows = rows.filter((r) => {
        const is = rows.length > 2 && TOTAL.test(cellAt(r, along)?.v ?? "");
        total ||= is;
        return !is;
      });
    // Lines not filled yet: a name and no number, or nothing at all.
    rows = rows.filter((r) => measured.some((c) => isNumber(cellAt(r, c))));
    if (!rows.length) return { why: "There is no number in these cells." };
    const cut = rows.length > MOST_ROWS || measured.length > MOST_SERIES;
    rows = rows.slice(0, MOST_ROWS);
    measured = measured.slice(0, MOST_SERIES);

    const names = rows.map((r) => (along === null ? String(r) : (cellAt(r, along)?.v ?? "")));
    const time = along !== null && rows.every((r) => isNumber(cellAt(r, along)));
    return {
      names,
      time,
      total,
      cut,
      along: along !== null && head !== null ? (cellAt(head, along)?.v ?? "") : "",
      series: measured.map((c) => ({
        name: (head !== null && cellAt(head, c)?.v) || `Column ${letter(c)}`,
        values: rows.map((r) => (isNumber(cellAt(r, c)) ? cellAt(r, c).n : null)),
        texts: rows.map((r) => cellAt(r, c)?.v ?? ""),
        percent: rows.filter((r) => /%\s*$/.test(cellAt(r, c)?.v ?? "")).length * 2 > rows.length,
      })),
    };
  }

  /** The series left out at first: percentages beside amounts, or what would lie
   *  flat on the axis of the first one (how many people, beside what it cost). */
  function hiddenAtFirst(chart) {
    const [first] = chart.series;
    const most = (s) => Math.max(...s.values.map((v) => Math.abs(v ?? 0)));
    const apart = (s) => s.percent !== first.percent || (most(s) > 0 && most(s) * 50 < most(first));
    return chart.series.filter(apart).map((s) => s.name);
  }

  /** The kind that reads best, until the user chooses. */
  function kindFor(chart) {
    if (chart.time && chart.names.length > 3) return "lines";
    if (chart.names.length > 40) return "lines";
    const longest = Math.max(...chart.names.map((n) => n.length));
    return chart.names.length > 6 || longest > 12 ? "bars" : "columns";
  }

  /** Round steps, from below the least to above the most, zero included. */
  function ticks(least, most, about = 4) {
    const low = Math.min(0, least);
    const high = Math.max(0, most);
    const raw = (high - low || 1) / about;
    const unit = 10 ** Math.floor(Math.log10(raw));
    const step = [1, 2, 2.5, 5, 10].map((m) => m * unit).find((s) => s >= raw * 0.999);
    const out = [];
    for (let i = Math.floor(low / step + 1e-9); i <= Math.ceil(high / step - 1e-9); i++) out.push(+(i * step).toPrecision(12));
    return out.length > 1 ? out : [0, step];
  }

  function short(value, percent, most) {
    if (percent) return `${+(value * 100).toFixed(1)}%`;
    if (most >= 10_000) {
      const [by, sign] = most >= 1e9 ? [1e9, "B"] : most >= 1e6 ? [1e6, "M"] : [1e3, "K"];
      return value ? `${+(value / by).toFixed(2)}${sign}` : "0";
    }
    return value.toLocaleString("en", { maximumFractionDigits: 6 });
  }

  function node(tag, className, text) {
    const e = document.createElement(tag);
    if (className) e.className = className;
    if (text != null) e.textContent = text;
    return e;
  }
  const SVG = "http://www.w3.org/2000/svg";
  function shape(tag, attributes) {
    const e = document.createElementNS(SVG, tag);
    for (const [k, v] of Object.entries(attributes)) e.setAttribute(k, v);
    return e;
  }
  const place = (e, box) => {
    for (const [k, v] of Object.entries(box)) e.style[k] = `${v}px`;
    return e;
  };

  /**
   * Draws in `host`. `hidden`: the names of the series left out; `toggle(name)`
   * is called when one is clicked in the legend.
   */
  function drawChart(host, chart, { kind, hidden, toggle, width }) {
    const theme = isLight() ? "light" : "dark";
    const colored = chart.series.map((s, i) => ({ ...s, color: COLORS[theme][i], on: !hidden.includes(s.name) }));
    let shown = colored.filter((s) => s.on);
    if (!shown.length) shown = [colored[0]];
    if (kind === "share") shown = shown.slice(0, 1);
    host.textContent = "";

    const tip = node("div", "chart-tip is-hidden");
    /** What the pointer is over, all series of that name at once. */
    const say = (i, x, y) => {
      tip.textContent = "";
      tip.appendChild(node("div", "chart-tip-name", chart.names[i] || "(no name)"));
      for (const s of shown) {
        const row = node("div", "chart-tip-row");
        const dot = node("span", "chart-dot");
        dot.style.background = s.color;
        row.append(dot, node("span", "chart-tip-series", s.name), node("span", "chart-tip-value", s.texts[i] || "–"));
        tip.appendChild(row);
      }
      tip.classList.remove("is-hidden");
      const w = tip.offsetWidth;
      place(tip, { left: Math.max(0, Math.min(x + 12, width - w)), top: Math.max(0, y - tip.offsetHeight - 10) });
    };
    const quiet = () => tip.classList.add("is-hidden");

    if (kind !== "share" && chart.series.length > 1) {
      const legend = node("div", "chart-legend");
      for (const s of colored) {
        const b = node("button", `chart-key${shown.some((x) => x.name === s.name) ? "" : " off"}`);
        b.type = "button";
        b.title = s.on ? `Hide ${s.name}` : `Show ${s.name}`;
        const dot = node("span", "chart-dot");
        dot.style.background = s.color;
        b.append(dot, node("span", "", s.name));
        b.addEventListener("click", () => toggle(s.name));
        legend.appendChild(b);
      }
      host.appendChild(legend);
    } else if (kind === "share" && chart.series.length > 1) {
      host.appendChild(node("div", "chart-note", shown[0].name));
    }

    const plot = node("div", "chart-plot");
    host.appendChild(plot);
    plot.appendChild(tip);
    if (kind === "share") return share(plot, chart, shown[0], theme, width);

    const all = shown.flatMap((s) => s.values).filter((v) => v !== null);
    const marks = ticks(Math.min(...all), Math.max(...all), kind === "bars" ? 3 : 4);
    const [low, high] = [marks[0], marks[marks.length - 1]];
    const percent = shown[0].percent;
    const most = Math.max(Math.abs(low), Math.abs(high));
    const label = (v) => short(v, percent, most);
    const count = chart.names.length;

    if (kind === "bars") {
      const side = Math.min(width * 0.38, 16 + 6.6 * Math.max(...chart.names.map((n) => n.length)));
      const thick = Math.max(6, Math.min(16, shown.length > 3 ? 8 : 14));
      const band = shown.length * (thick + 2) + 10;
      // The number at the tip, when there is one bar for each name.
      const room = shown.length === 1 ? 8 + 6.6 * Math.max(...shown[0].texts.map((t) => t.length)) : 8;
      const across = width - side - room;
      const x = (v) => side + ((v - low) / (high - low)) * across;
      plot.style.height = `${count * band + 22}px`;
      for (const m of marks) {
        plot.appendChild(place(node("div", `chart-grid upright${m === 0 ? " base" : ""}`), { left: x(m), top: 0, height: count * band }));
        plot.appendChild(place(node("div", "chart-tick middle", label(m)), { left: x(m) - 30, top: count * band + 5, width: 60 }));
      }
      chart.names.forEach((name, i) => {
        const row = place(node("div", "chart-band"), { left: 0, top: i * band, width, height: band });
        row.appendChild(place(node("div", "chart-name", name), { left: 0, top: band / 2 - 9, width: side - 10 }));
        shown.forEach((s, j) => {
          const v = s.values[i];
          if (v === null) return;
          const [a, b] = [x(Math.min(0, v)), x(Math.max(0, v))];
          const bar = node("div", `chart-bar ${v < 0 ? "to-left" : "to-right"}`);
          bar.style.background = s.color;
          row.appendChild(place(bar, { left: a, top: 5 + j * (thick + 2), width: Math.max(v ? 1 : 0, b - a), height: thick }));
          if (shown.length === 1) row.appendChild(place(node("div", "chart-end", s.texts[i]), { left: x(Math.max(0, v)) + 6, top: band / 2 - 9 }));
        });
        row.addEventListener("mousemove", (e) => say(i, e.clientX - plot.getBoundingClientRect().left, i * band));
        plot.appendChild(row);
      });
      plot.addEventListener("mouseleave", quiet);
      return;
    }

    const height = 220;
    const side = 14 + 7.2 * Math.max(...marks.map((m) => label(m).length));
    const across = width - side - 8;
    const y = (v) => height - ((v - low) / (high - low)) * (height - 10);
    plot.style.height = `${height + 24}px`;
    for (const m of marks) {
      plot.appendChild(place(node("div", `chart-grid${m === 0 ? " base" : ""}`), { left: side, top: y(m), width: across }));
      plot.appendChild(place(node("div", "chart-tick", label(m)), { left: 0, top: y(m) - 8, width: side - 8 }));
    }
    const band = across / count;
    const middle = (i) => side + (i + 0.5) * band;
    // As many names as fit side by side, the first always.
    const wide = 10 + 6.4 * Math.max(...chart.names.map((n) => n.length));
    const every = Math.max(1, Math.ceil(Math.min(wide, 90) / band));
    chart.names.forEach((name, i) => {
      if (i % every) return;
      const w = Math.min(band * every, 90);
      const left = Math.max(0, Math.min(middle(i) - w / 2, width - w));
      plot.appendChild(place(node("div", "chart-tick middle", name), { left, top: height + 6, width: w }));
    });

    const over = place(node("div", "chart-over is-hidden"), { top: 0, height });
    plot.appendChild(over);
    if (kind === "columns") {
      const inside = Math.min(band * 0.76, shown.length * 26);
      const thick = Math.max(1, inside / shown.length - (inside / shown.length > 4 ? 2 : 0));
      chart.names.forEach((_, i) =>
        shown.forEach((s, j) => {
          const v = s.values[i];
          if (v === null) return;
          const bar = node("div", `chart-bar ${v < 0 ? "to-bottom" : "to-top"}`);
          bar.style.background = s.color;
          const [top, bottom] = [y(Math.max(0, v)), y(Math.min(0, v))];
          plot.appendChild(place(bar, { left: middle(i) - inside / 2 + (j * inside) / shown.length, top, width: thick, height: Math.max(v ? 1 : 0, bottom - top) }));
        }),
      );
    } else {
      const svg = shape("svg", { width, height: height + 6, viewBox: `0 0 ${width} ${height + 6}` });
      svg.setAttribute("class", "chart-lines");
      for (const s of shown) {
        // A missing number is a gap, not a zero.
        let d = "";
        s.values.forEach((v, i) => {
          if (v !== null) d += `${i && s.values[i - 1] !== null ? "L" : "M"}${middle(i).toFixed(1)} ${y(v).toFixed(1)}`;
        });
        svg.appendChild(shape("path", { d, fill: "none", stroke: s.color, "stroke-width": 2, "stroke-linejoin": "round", "stroke-linecap": "round" }));
        const last = s.values.findLastIndex((v) => v !== null);
        if (last >= 0) svg.appendChild(shape("circle", { cx: middle(last).toFixed(1), cy: y(s.values[last]).toFixed(1), r: 4, fill: s.color }));
      }
      plot.appendChild(svg);
    }
    const catcher = place(node("div", "chart-catch"), { left: side, top: 0, width: across, height: height + 24 });
    catcher.addEventListener("mousemove", (e) => {
      const at = e.clientX - plot.getBoundingClientRect().left;
      const i = Math.max(0, Math.min(count - 1, Math.floor((at - side) / band)));
      over.classList.remove("is-hidden");
      if (kind === "columns") place(over, { left: side + i * band, width: band });
      else place(over, { left: middle(i), width: 1 });
      const highest = Math.min(...shown.map((s) => (s.values[i] === null ? height : y(s.values[i]))));
      say(i, middle(i), Math.max(highest, 70));
    });
    catcher.addEventListener("mouseleave", () => (over.classList.add("is-hidden"), quiet()));
    plot.appendChild(catcher);
  }

  /** Parts of a whole: a ring, and what each part is beside it. */
  function share(plot, chart, s, theme, width) {
    if (s.values.some((v) => v !== null && v < 0)) return plot.appendChild(node("p", "chart-note", "Some of these are below zero: they are not parts of a whole."));
    let parts = s.values.map((v, i) => ({ name: chart.names[i] || "(no name)", value: v ?? 0, text: s.texts[i] })).filter((x) => x.value > 0);
    const sum = parts.reduce((a, x) => a + x.value, 0);
    if (!sum) return plot.appendChild(node("p", "chart-note", "All of these are zero."));
    // Past eight, the smallest are told together.
    if (parts.length > MOST_SERIES) {
      const kept = new Set([...parts].sort((a, b) => b.value - a.value).slice(0, MOST_SERIES - 1));
      const rest = parts.filter((x) => !kept.has(x));
      parts = parts.filter((x) => kept.has(x));
      parts.push({ name: `${rest.length} others`, value: rest.reduce((a, x) => a + x.value, 0), text: "" });
    }
    const size = Math.min(180, width);
    const middle = size / 2;
    const svg = shape("svg", { width: size, height: size, viewBox: `0 0 ${size} ${size}` });
    svg.setAttribute("class", "chart-ring");
    const list = node("div", "chart-parts");
    let from = 0;
    const at = (turn, r) => `${(middle + r * Math.sin(turn * 2 * Math.PI)).toFixed(2)} ${(middle - r * Math.cos(turn * 2 * Math.PI)).toFixed(2)}`;
    const [outer, inner] = [middle - 1, middle * 0.62];
    // 2 px between two parts, along the ring.
    const gap = parts.length > 1 ? 1 / (2 * Math.PI * outer) : 0;
    parts.forEach((x, i) => {
      const part = x.value / sum;
      const color = COLORS[theme][i];
      if (parts.length === 1) svg.appendChild(shape("circle", { cx: middle, cy: middle, r: (outer + inner) / 2, fill: "none", stroke: color, "stroke-width": outer - inner }));
      else {
        const [a, b] = [from + Math.min(gap, part / 3), from + part - Math.min(gap, part / 3)];
        const large = b - a > 0.5 ? 1 : 0;
        svg.appendChild(shape("path", { fill: color, d: `M${at(a, outer)}A${outer} ${outer} 0 ${large} 1 ${at(b, outer)}L${at(b, inner)}A${inner} ${inner} 0 ${large} 0 ${at(a, inner)}Z` }));
      }
      from += part;
      const row = node("div", "chart-part");
      const dot = node("span", "chart-dot");
      dot.style.background = color;
      row.append(dot, node("span", "chart-part-name", x.name), node("span", "chart-part-value", x.text), node("span", "chart-part-share", `${(part * 100).toFixed(part < 0.1 ? 1 : 0)}%`));
      list.appendChild(row);
    });
    plot.append(svg, list);
  }

  window.charts = { isLight, themeChanged: () => (light = null), around, readChart, hiddenAtFirst, kindFor, ticks, drawChart };
})();
