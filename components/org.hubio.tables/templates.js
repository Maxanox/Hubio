// Tables to start from: shown when no workbook is open. Each is a sheet as
// anyone would type it (values and formulas), then how it looks. The example
// lines are there to be written over.
"use strict";

(() => {
  const HEAD = { bold: true, fillColor: "#5457b8", textColor: "#ffffff" };
  const MONEY = { numberFormat: "#,##0.00" };
  const DATE = { numberFormat: "d mmm" };
  const PERCENT = { numberFormat: "0%" };
  const TOTAL = { bold: true };

  const budget = [["Rent", 850, 850], ["Food", 320, 214.6], ["Transport", 75, 75], ["Phone and internet", 45, 45], ["Going out", 120, 64], ["Savings", 200, 0]];
  const trip = [["Train", "Everyone", 312, 2], ["Hotel, 4 nights", "Everyone", 420, 2], ["Meals", "Everyone", 260, 2], ["Museum", "Me", 18, 1]];
  const tasks = [["Write down what is wanted", "Me", 0, "Done"], ["Ask for prices", "Me", 3, "Doing"], ["Choose", "Everyone", 7, "To do"], ["Start", "", 14, "To do"]];

  /** Lines, then room for more under them, before the total. */
  const room = (lines, all, line) => Array.from({ length: all }, (_, i) => line(lines[i], i + 2));

  window.TEMPLATES = [
    {
      name: "Monthly budget",
      what: "What you planned, what you spent, what is left.",
      sheet: "Month",
      rows: [
        ["Category", "Planned", "Spent", "Left", "Used"],
        ...room(budget, 12, (l, r) => [...(l ?? [null, null, null]), `=IF(A${r}="","",B${r}-C${r})`, `=IF(N(B${r})=0,"",C${r}/B${r})`]),
        ["Total", "=SUM(B2:B13)", "=SUM(C2:C13)", "=B14-C14", '=IF(B14=0,"",C14/B14)'],
      ],
      looks: [[["A1:E1"], HEAD], [["B1:E1"], { horizontal: "right" }], [["B2:D14"], MONEY], [["E2:E14"], PERCENT], [["A14:E14"], TOTAL]],
      widths: [["A", 190], ["B:E", 100]],
    },
    {
      name: "Trip budget",
      what: "Each cost, and what it comes to per person.",
      sheet: "Trip",
      rows: [
        ["What", "For", "Cost", "People", "Each"],
        ...room(trip, 12, (l, r) => [...(l ?? [null, null, null, null]), `=IF(N(D${r})=0,"",C${r}/D${r})`]),
        ["Total", null, "=SUM(C2:C13)", null, "=SUM(E2:E13)"],
      ],
      looks: [[["A1:E1"], HEAD], [["C1:E1"], { horizontal: "right" }], [["C2:C14", "E2:E14"], MONEY], [["A14:E14"], TOTAL]],
      widths: [["A", 200], ["B", 120], ["C:E", 90]],
    },
    {
      name: "Task tracker",
      what: "Who does what, by when, and how far along it is.",
      sheet: "Tasks",
      rows: [
        ["Task", "Who", "Due", "Status", null, "Done"],
        ...tasks.map(([task, who, days, status], i) => [task, who, { days }, status, null, i === 0 ? '=COUNTIF(D2:D200,"Done")/MAX(1,COUNTA(A2:A200))' : null]),
      ],
      looks: [[["A1:D1", "F1"], HEAD], [["C1", "F1"], { horizontal: "right" }], [["C2:C200"], DATE], [["F2"], { ...PERCENT, bold: true }]],
      widths: [["A", 260], ["B", 120], ["C:D", 90], ["E", 30], ["F", 80]],
    },
    {
      name: "Savings plan",
      what: "Put some aside each month, see where it goes.",
      sheet: "Plan",
      rows: [
        ["Start with", 500, null, "Month", "Added", "Interest", "Saved"],
        ...Array.from({ length: 24 }, (_, i) => {
          const r = i + 2;
          const before = i ? `G${r - 1}` : "$B$1";
          const side = [["Each month", 150], ["Interest a year", 0.03]][i] ?? [null, null];
          return [...side, null, i + 1, "=$B$2", `=${before}*$B$3/12`, `=${before}+E${r}+F${r}`];
        }),
      ],
      looks: [[["D1:G1"], { ...HEAD, horizontal: "right" }], [["A1:A3"], { bold: true }], [["B1:B2", "E2:G25"], MONEY], [["B3"], { numberFormat: "0.0%" }]],
      widths: [["A", 130], ["B", 100], ["C", 30], ["D", 70], ["E:G", 100]],
    },
  ];

  /** The rows of a template, its dates counted from today. */
  window.templateRows = (t, today = new Date()) =>
    t.rows.map((row) =>
      row.map((v) => {
        if (v === null || typeof v !== "object") return v === "" ? null : v;
        const at = new Date(today.getFullYear(), today.getMonth(), today.getDate() + v.days);
        const two = (n) => String(n).padStart(2, "0");
        return `${at.getFullYear()}-${two(at.getMonth() + 1)}-${two(at.getDate())}`;
      }),
    );

  /** What gives it its look, once it is written. */
  window.templateEdits = (t) => [
    ...t.looks.map(([ranges, format]) => ({ kind: "formatCells", sheet: t.sheet, ranges, format })),
    ...t.widths.map(([columns, widthInPixels]) => ({ kind: "setColumnWidths", sheet: t.sheet, columns, widthInPixels })),
    { kind: "setSheetSettings", sheet: t.sheet, lastFrozenRow: 1 },
  ];
})();
