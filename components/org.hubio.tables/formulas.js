// What a spreadsheet does with the text of its cells, away from the page: the
// addresses of a formula follow it when it is copied elsewhere, and a few
// cells pulled further go on as a series. Tested in ui/tests/formulas.test.ts.
"use strict";

window.formulas = (() => {
  const LAST_COLUMN = 16384;
  const LAST_ROW = 1048576;

  function letters(c) {
    let s = "";
    for (let n = c; n > 0; n = Math.floor((n - 1) / 26)) s = String.fromCharCode(65 + ((n - 1) % 26)) + s;
    return s;
  }
  const column = (l) => [...l.toUpperCase()].reduce((n, x) => n * 26 + x.charCodeAt(0) - 64, 0);

  // Texts and quoted sheet names are left alone; then whole columns (A:C),
  // whole rows (2:4), and cells (B3). A name followed by "(" is a function.
  const PARTS = new RegExp(
    [
      '"(?:[^"]|"")*"',
      "'(?:[^']|'')*'",
      "(?<![\\w.$])(\\$?)([A-Z]{1,3}):(\\$?)([A-Z]{1,3})(?![\\w(.!])",
      "(?<![\\w.$])(\\$?)(\\d{1,7}):(\\$?)(\\d{1,7})(?![\\w(.])",
      "(?<![\\w.$])(\\$?)([A-Z]{1,3})(\\$?)(\\d{1,7})(?![\\w(!])",
    ].join("|"),
    "gi",
  );

  /** The same formula, `dr` rows lower and `dc` columns further right. */
  function moved(formula, dr, dc) {
    if (!formula.startsWith("=") || (!dr && !dc)) return formula;
    const col = (fixed, l) => {
      const c = column(l) + (fixed ? 0 : dc);
      return c >= 1 && c <= LAST_COLUMN ? fixed + (fixed ? l : letters(c)) : null;
    };
    const row = (fixed, n) => {
      const r = Number(n) + (fixed ? 0 : dr);
      return r >= 1 && r <= LAST_ROW ? fixed + r : null;
    };
    return formula.replace(PARTS, (all, a1, a, b1, b, r1, r, s1, s, x1, x, y1, y) => {
      let pieces;
      if (a) pieces = [col(a1, a), ":", col(b1, b)];
      else if (r) pieces = [row(r1, r), ":", row(s1, s)];
      else if (x) pieces = [col(x1, x), row(y1, y)];
      else return all;
      return pieces.includes(null) ? "#REF!" : pieces.join("");
    });
  }

  const NAMES = [
    "Monday Tuesday Wednesday Thursday Friday Saturday Sunday",
    "Mon Tue Wed Thu Fri Sat Sun",
    "January February March April May June July August September October November December",
    "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec",
    "lundi mardi mercredi jeudi vendredi samedi dimanche",
    "janvier février mars avril mai juin juillet août septembre octobre novembre décembre",
  ].map((l) => l.split(" "));

  /** The word at `i` in its list, in the case of the first one. */
  const inCase = (word, like) =>
    like === like.toUpperCase() ? word.toUpperCase()
      : like === like.toLowerCase() ? word.toLowerCase()
        : word[0].toUpperCase() + word.slice(1);

  /** Numbers written as they are typed: no "0.30000000000000004". */
  const tidy = (n) => String(Number(n.toPrecision(12)));
  const NUMBER = /^-?(0|[1-9]\d*)(\.\d+)?$/;
  /** A date kept as a text, as in a .csv ('2026-01-05). */
  const DAY = /^('?)(\d{4}-\d{2}-\d{2})$/;
  const DAY_MS = 86_400_000;
  const mod = (a, n) => ((a % n) + n) % n;

  /**
   * What follows `cells` ({ in, date }) along a row or a column: a function
   * that gives the content at a distance from the first one (cells.length is
   * the next, -1 the one before). `along`: "row" (downwards) or "col".
   */
  function series(cells, along) {
    const n = cells.length;
    const texts = cells.map((x) => x.in ?? "");
    const repeat = (i) => {
      const from = mod(i, n);
      return along === "row" ? moved(texts[from], i - from, 0) : moved(texts[from], 0, i - from);
    };
    if (texts.some((t) => t === "" || t.startsWith("="))) return repeat;
    /** Goes on by the same step, from numbers to a text. */
    const steady = (numbers, step, write) => {
      const s = numbers.length > 1 ? numbers[1] - numbers[0] : step;
      if (numbers.some((x, i) => i && Math.abs(x - numbers[i - 1] - s) > 1e-9)) return null;
      return (i) => write(numbers[0] + s * i);
    };
    if (texts.every((t) => NUMBER.test(t))) {
      // One number alone is copied; one date goes on to the next day.
      const dates = cells.every((x) => x.date);
      return (n > 1 || dates ? steady(texts.map(Number), 1, tidy) : null) ?? repeat;
    }
    for (const list of NAMES) {
      const places = texts.map((t) => list.findIndex((w) => w.toLowerCase() === t.toLowerCase()));
      if (places.includes(-1)) continue;
      return steady(places, 1, (x) => inCase(list[mod(x, list.length)], texts[0])) ?? repeat;
    }
    const days = texts.map((t) => DAY.exec(t));
    if (days.every((m) => m && Number.isFinite(Date.parse(m[2])))) {
      return steady(days.map((m) => Date.parse(m[2]) / DAY_MS), 1,
        (x) => days[0][1] + new Date(x * DAY_MS).toISOString().slice(0, 10)) ?? repeat;
    }
    // "Week 1", "Item 09", "007": the number at the end goes on.
    const ends = texts.map((t) => /^((?:.*\D)?)(\d{1,9})$/s.exec(t));
    if (ends.every((m) => m && m[1] === ends[0][1])) {
      const wide = ends[0][2].startsWith("0") ? ends[0][2].length : 0;
      return steady(ends.map((m) => Number(m[2])), 1,
        (x) => ends[0][1] + String(Math.abs(x)).padStart(wide, "0")) ?? repeat;
    }
    return repeat;
  }

  return { moved, series, letters, column };
})();
