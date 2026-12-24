// The top bar's breadcrumb ("Hubs › Lisbon trip › Web") and the logo's
// "Go anywhere" menu (docs/barre.md).
//
// The bar belongs to the layout; what it shows of the open hub (its name,
// its tabs, the one on screen) comes from the hub page, which sets it here
// and receives the choice made in the breadcrumb menu. This module also
// holds:
// - the open menu (one at a time: a breadcrumb segment, or the logo);
// - the app hidden while a menu is open (the menu is drawn by the home
//   page, and an app open in the zone would cover it);
// - when a menu last closed, so the hub page does not think its app was
//   left because the home page came to the front.

import { shell } from "./shell.js";
import type { HubMember } from "./hubs.js";

/** A hub tab, as the breadcrumb shows it. */
export interface BreadcrumbTab {
  /** What identifies it in the hub page (`overview`, `threads`,
   *  `activity`, `web`, or a member's key). */
  key: string;
  label: string;
  /** The icon: a known kind (see Trail.svelte). */
  icon:
    | "overview"
    | "doc"
    | "file"
    | "app"
    | "threads"
    | "activity"
    | "web";
  /** What is written on the right in the menu ("Doc", "3 threads"). */
  detail?: string;
  /** An approval is waiting in this tab. */
  waiting?: boolean;
}

/** An action at the bottom of the tab menu ("Arrange the overview"). */
export interface BreadcrumbAction {
  key: string;
  label: string;
  icon: "arrange";
}

/** What a hub page gives the breadcrumb. */
export interface BreadcrumbHub {
  id: string;
  /** Which hub page set it (the page is reused from hub to hub): only
   *  that page takes it back when it goes. */
  owner?: string;
  name: string;
  tabs: BreadcrumbTab[];
  /** The tab on screen. */
  tab: string;
  actions: BreadcrumbAction[];
  choose: (key: string) => void;
  act: (key: string) => void;
  /** True if the hub already has this (a member or a tagged note). */
  has: (m: HubMember) => boolean;
  /** Puts something in the hub (docs/barre.md, "Go to or add a tab"):
   *  `open` shows its tab afterwards, `stay` does not, `drop` does not and
   *  says a refusal in Pulse (nothing else would). Returns an error
   *  message, or nothing. */
  add: (m: HubMember, how: "open" | "stay" | "drop") => Promise<string | void>;
  /** Opens a Web page in the hub's Web tab (an address the user typed). */
  openWeb: (url: string) => Promise<string | void>;
}

/** The tabs every hub has: switching hub keeps them. */
export const FIXED_TABS = ["overview", "threads", "activity", "web"];

/** The menu of the machine itself, at the right of the bar. */
export const MACHINE_MENU = -2;
/** The files from the Web, beside it. */
export const DOWNLOADS_MENU = -3;
/** A menu of the right end of the bar, not of the trail. */
export const atTheRight = (menu: number | null) => menu !== null && menu <= MACHINE_MENU;

class Breadcrumb {
  /** The hub on screen (set by its page), or null. */
  hub: BreadcrumbHub | null = $state(null);
  /** The open menu: a segment index, -1 for the logo, MACHINE_MENU. */
  menu: number | null = $state(null);
  /** When a menu last closed (ms). */
  closedAt = 0;
  /** Asks the trail to open the tab menu, field focused (Ctrl+Shift+A
   *  in a hub): bumped by `openTabMenu`, watched by Trail.svelte. */
  tabMenuAsked = $state(0);
  /** The app the menu hid, brought back when it closes. */
  #hiddenApp: number | null = null;

  /** Opens a menu (or closes it if it is the same one). */
  async open(i: number) {
    if (this.menu === i) return this.close();
    this.menu = i;
    // An app is drawn over the home page: hidden while the menu is open.
    try {
      const w = await shell.windows();
      const front = w.windows.find((x) => x.focused && !x.home);
      if (front && this.menu !== null) {
        this.#hiddenApp = front.id;
        await shell.home();
      }
    } catch {
      // Outside the shell: nothing to hide.
    }
  }

  /** Closes the menu; with `restore`, the hidden app comes back (we did not
   *  go anywhere else). Without it, returns the hidden app (to hand to a
   *  modal through session.handedApp, which brings it back on close). */
  close(restore = true): number | null {
    if (this.menu === null) return null;
    this.menu = null;
    this.closedAt = Date.now();
    const id = this.#hiddenApp;
    this.#hiddenApp = null;
    if (id !== null && restore) shell.focus(id).catch(() => {});
    return restore ? null : id;
  }

  /** Opens the hub's tab menu, "Go to or add a tab" (Ctrl+Shift+A). */
  openTabMenu() {
    this.tabMenuAsked++;
  }

  /** True if a menu is open or just closed (the app is coming back). */
  recent = () => this.menu !== null || Date.now() - this.closedAt < 2000;
}

export const breadcrumb = new Breadcrumb();
