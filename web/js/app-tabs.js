/**
 * The app's two top-level tabs: TrailGraph (the map view, first) and Edge Mapper. Both views stay
 * in the page; switching hides one and shows the other. The open tab is kept in the address
 * (`#edge-mapper`), so a reload or a shared link opens the same tab.
 */

export const APP_TABS = Object.freeze({
  TRAILGRAPH: "trailgraph",
  EDGE_MAPPER: "edge-mapper",
});

/** Fired on `window` after a switch, with `detail.tab`. */
export const APP_TAB_CHANGED_EVENT = "trailgraph:app-tab-changed";

const VIEW_IDS = Object.freeze({
  [APP_TABS.TRAILGRAPH]: "main-view",
  [APP_TABS.EDGE_MAPPER]: "edge-mapper-view",
});

const HIDDEN_CLASS = "app-tab-hidden";

let activeTab = null;

/** The tab named by an address hash (`#edge-mapper`), TrailGraph for anything else. */
export function tabFromHash(hash) {
  return String(hash || "").replace(/^#/, "") === APP_TABS.EDGE_MAPPER ? APP_TABS.EDGE_MAPPER : APP_TABS.TRAILGRAPH;
}

export function getActiveAppTab() {
  return activeTab;
}

function syncTabButtons() {
  for (const button of document.querySelectorAll("[data-app-tab]")) {
    const isActive = button.dataset.appTab === activeTab;
    button.setAttribute("role", "tab");
    button.setAttribute("aria-selected", isActive ? "true" : "false");
  }
}

/** Show `tabName`'s view and hide the other one. */
export function showAppTab(tabName, { updateHash = true } = {}) {
  const nextTab = VIEW_IDS[tabName] ? tabName : APP_TABS.TRAILGRAPH;
  if (nextTab === activeTab) return;
  activeTab = nextTab;
  for (const [tab, viewId] of Object.entries(VIEW_IDS)) {
    const view = document.getElementById(viewId);
    if (view) view.classList.toggle(HIDDEN_CLASS, tab !== nextTab);
  }
  syncTabButtons();
  if (updateHash) {
    const hash = nextTab === APP_TABS.EDGE_MAPPER ? "#" + APP_TABS.EDGE_MAPPER : "";
    if (window.location.hash !== hash) {
      history.replaceState(history.state, "", window.location.pathname + window.location.search + hash);
    }
  }
  window.dispatchEvent(new CustomEvent(APP_TAB_CHANGED_EVENT, { detail: { tab: nextTab } }));
}

/** Wire the tab buttons and open the tab the address names. */
export function initAppTabs() {
  for (const button of document.querySelectorAll("[data-app-tab]")) {
    button.addEventListener("click", () => showAppTab(button.dataset.appTab));
  }
  window.addEventListener("hashchange", () => showAppTab(tabFromHash(window.location.hash), { updateHash: false }));
  showAppTab(tabFromHash(window.location.hash), { updateHash: false });
}
