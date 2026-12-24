// The list of an app that opens one thing at a time, and its menu of rare
// actions (hubio://theme/pane.js, with pane.css). Used by Docs and Tables.
//
//   const pane = hubioPane({ app, toggles, more, menu });
//   pane.opened(true);   // something is open: the list folds, unless kept
//
// The list is there while nothing is open. Once something is, it folds: what is
// open is named in the breadcrumb, whose menu has the others. Shown again by
// hand (the button, Ctrl+Shift+L), it stays, and that is remembered.
(() => {
  const KEY = "pane";
  const NARROW = 760; // pane.css

  window.hubioPane = ({ app, toggles = [], more = null, menu = null, onchange = () => {} }) => {
    const storage = window.hubio?.storage;
    let something = false;
    let kept = false; // the person wants the list beside what is open
    let peek = false; // little room: the list, for now, in place of it

    function draw() {
      const narrow = window.innerWidth <= NARROW;
      const folded = something && !(narrow ? peek : kept);
      if (app.classList.contains("folded") !== folded) app.classList.toggle("folded", folded);
      for (const b of toggles) {
        b.classList.toggle("is-hidden", !something);
        b.classList.toggle("is-on", !folded);
        b.title = `${folded ? "Show" : "Hide"} the list (Ctrl+Shift+L)`;
        b.setAttribute("aria-label", b.title);
      }
      setTimeout(onchange, 0); // after the app's own script
    }
    function toggle() {
      if (!something) return;
      if (window.innerWidth <= NARROW) peek = !peek;
      else {
        kept = !kept;
        storage?.set(KEY, kept).catch(() => {});
      }
      draw();
    }
    function shut() {
      menu?.classList.add("is-shut");
      more?.classList.remove("is-on");
    }

    for (const b of toggles) b.addEventListener("click", toggle);
    document.addEventListener("keydown", (e) => {
      if (e.ctrlKey && e.shiftKey && !e.altKey && e.key.toLowerCase() === "l") {
        e.preventDefault();
        toggle();
      } else if (e.key === "Escape" && menu && !menu.classList.contains("is-shut")) {
        e.stopPropagation();
        shut();
      }
    }, true);
    window.addEventListener("resize", draw);
    if (more && menu) {
      more.addEventListener("click", () => {
        if (!menu.classList.contains("is-shut")) return shut();
        menu.classList.remove("is-shut");
        more.classList.add("is-on");
        const b = more.getBoundingClientRect();
        const m = menu.getBoundingClientRect();
        menu.style.left = `${Math.max(8, Math.min(b.right - m.width, window.innerWidth - m.width - 8))}px`;
        menu.style.top = `${b.bottom + 4}px`;
      });
      // An action that asks for a second click (data-stay) keeps it open.
      menu.addEventListener("click", (e) => {
        const b = e.target.closest("button");
        if (b && !b.hasAttribute("data-stay")) shut();
      });
      document.addEventListener("mousedown", (e) => {
        if (!menu.contains(e.target) && !more.contains(e.target)) shut();
      }, true);
      window.addEventListener("blur", shut);
    }
    storage?.get(KEY, false).then((v) => {
      kept = v === true;
      draw();
    }).catch(() => {});
    draw();
    return {
      opened(yes) {
        peek = false;
        something = yes;
        if (!yes) shut();
        draw();
      },
      shut,
    };
  };

  // What is open is in sight in its list, once each time something else is
  // opened: after that, the list stays where the person scrolled it.
  let shown = null;
  window.hubioPane.reveal = (list, id) => {
    const on = list.querySelector(".active, .is-active");
    if (!id) shown = null;
    if (!id || id === shown || !on || !list.clientHeight) return;
    shown = id;
    const [box, room] = [on.getBoundingClientRect(), list.getBoundingClientRect()];
    if (box.top < room.top || box.bottom > room.bottom)
      list.scrollTop += box.top - room.top - (room.height - box.height) / 2;
  };
})();
