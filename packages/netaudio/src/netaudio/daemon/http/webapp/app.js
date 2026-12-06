import { startColorScheme } from "./color-scheme.js";
import { t } from "./i18n.js";
import { Icon } from "./icons.js";
import "./ui-preferences.js";
import { inventoryFilters, saveRoutingFilters } from "./device-filters.js";
import { DeviceFilterPanel } from "./filter-panel.js";
import { ContextSelector } from "./ddm-connections.js";
import { html, render, useEffect, useLayoutEffect, useRef, useState } from "./lib/preact.js";
import { CommandPalette, openPalette } from "./palette.js";
import { location, navigate, startRouter } from "./router.js";
import { matchesCommandKey } from "./shortcuts.js";
import { connect, contextDevices } from "./store.js";
import { ddmView } from "./views/ddm.js";
import { devicesView, clockStatusView, networkStatusView } from "./views/devices.js";
import { visibleNavigation } from "./navigation.js";
import { eventsView } from "./views/events.js";
import { routingView } from "./views/routing.js";
import { subscriptionsView } from "./views/subscriptions.js";
import { shureView } from "./views/shure.js";
import { settingsView } from "./views/settings.js";
import { presetsView } from "./views/presets.js";

const VIEWS = [
  devicesView,
  clockStatusView,
  networkStatusView,
  routingView,
  subscriptionsView,
  presetsView,
  ddmView,
  shureView,
  eventsView,
  settingsView,
];

function viewById(identifier) {
  return VIEWS.find((view) => view.id === identifier) || routingView;
}

function ViewTabs() {
  return html`<nav class="view-tabs" aria-label=${t("Views")}>
    ${visibleNavigation.value.map((view) => html`<a key=${view.id} href=${view.path}
      aria-current=${location.value.view === view.id ? "page" : null}>${view.tab || view.label}</a>`)}
  </nav>`;
}

function ViewSwitcher() {
  const slot = useRef(null);
  const measure = useRef(null);
  const [fits, setFits] = useState(true);
  useLayoutEffect(() => {
    const update = () => {
      if (slot.current && measure.current) setFits(measure.current.scrollWidth <= slot.current.clientWidth);
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(slot.current);
    observer.observe(measure.current);
    return () => observer.disconnect();
  }, []);
  return html`<div class="view-switcher" ref=${slot}>
    <div class="view-tabs view-tabs-measure" ref=${measure} aria-hidden="true">
      ${visibleNavigation.value.map((view) => html`<span key=${view.id}>${view.tab || view.label}</span>`)}
    </div>
    ${fits ? html`<${ViewTabs} />` : html`<${ViewPicker} />`}
  </div>`;
}

function ViewPicker() {
  const pointerSelection = useRef(false);
  return html`<select class="select view-picker" aria-label=${t("View")} value=${visibleNavigation.value.find((view) => view.id === location.value.view)?.path || "/devices"}
    onPointerDown=${() => { pointerSelection.current = true; }}
    onKeyDown=${() => { pointerSelection.current = false; }}
    onChange=${(event) => {
      navigate(event.currentTarget.value);
      if (pointerSelection.current) {
        event.currentTarget.blur();
        pointerSelection.current = false;
      }
    }}>
    ${visibleNavigation.value.map((view) => html`<option value=${view.path}>${view.label}</option>`)}
  </select>`;
}

function TopBar({ compact, filtersAvailable, filtersOpen }) {
  const panel = compact ? "top-panel" : "sidebar";
  return html`
    <header class="topbar">
      ${filtersAvailable ? html`<button type="button" class="header-icon-button filter-panel-toggle"
        aria-label=${filtersOpen ? t("Hide filters") : t("Show filters")}
        title=${filtersOpen ? t("Hide filters") : t("Show filters")}
        aria-expanded=${filtersOpen} aria-controls="inventory-filters"
        onClick=${() => saveRoutingFilters({ ...inventoryFilters.value, panelOpen: !filtersOpen })}>
        <${Icon} name=${`${panel}-${filtersOpen ? "close" : "open"}`} />
      </button>` : html`<span class="filter-panel-toggle-slot" aria-hidden="true"></span>`}
      <a class="brand" href="/routing" aria-label="netaudio">
        <svg class="brand-mark" viewBox="0 0 64 64" aria-hidden="true">
          <rect width="64" height="64" rx="13" fill="#ff2323" />
          <g fill="#000000">
            <rect x="10" y="36" width="8" height="16" rx="3" />
            <rect x="22" y="22" width="8" height="30" rx="3" />
            <rect x="34" y="30" width="8" height="22" rx="3" />
            <rect x="46" y="16" width="8" height="36" rx="3" />
          </g>
        </svg>
        ${compact ? null : html`<span class="brand-name" aria-hidden="true">netaudio</span>`}
      </a>
      ${compact ? html`<${ViewPicker} />` : html`<${ViewSwitcher} />`}
      ${compact ? null : html`<${ContextSelector} />`}
      <div class="topbar-controls">
        <button type="button" class="header-icon-button" aria-label=${t("Search")} title=${t("Search")} onClick=${openPalette}>
          <${Icon} name="search" />
        </button>
      </div>
    </header>
  `;
}

const ORIGINAL_NETAUDIO = "https://github.com/chris-ritsen/network-audio-controller";
const SOURCE_CODE = "https://github.com/BRCook/netaudio";

function Credits() {
  return html`<footer class="credits">
    <h2>${t("Credits")}</h2>
    <p><a href=${ORIGINAL_NETAUDIO} target="_blank" rel="noopener">Chris Ritsen</a>: ${t("wrote the original netaudio, which this fork is built on. His work is what made this fork possible. If netaudio is useful to you, please go and thank him.")}</p>
    <p><strong>Benjamin R. Cook</strong>: ${t("principal author and designer.")}</p>
    <p><strong>${t("Claude, by Anthropic")}</strong>: ${t("wrote most of the code for this fork's changes and the first drafts of their documentation, from the author's designs.")}</p>
    <p>${t("netaudio is free software under the AGPL-3.0-or-later.")} <a href=${SOURCE_CODE} target="_blank" rel="noopener">${t("Source code")}</a>. ${t("Dante is a trademark of Audinate. netaudio isn't affiliated with or endorsed by Audinate.")}</p>
  </footer>`;
}

function Content({ compact, filtersOpen }) {
  const current = location.value;
  const view = viewById(current.view);
  return html`<div class=${`app-workspace${filtersOpen ? " with-filters" : ""}`}>
    ${filtersOpen ? html`<div id="inventory-filters" class="routing-filter-container">
      ${compact ? html`<${ContextSelector} />` : null}
      <${DeviceFilterPanel} all=${Object.values(contextDevices.value)} filters=${inventoryFilters.value} onChange=${saveRoutingFilters} />
    </div>` : null}
    <main class=${`content${current.parameters.device ? " selectable-content" : ""}`} id="content">
    <${view.component} location=${current} />
    <${Credits} />
  </main></div>`;
}

function App() {
  const [compact, setCompact] = useState(() => window.matchMedia("(max-width: 900px)").matches);
  useEffect(() => {
    const media = window.matchMedia("(max-width: 900px)");
    const update = () => setCompact(media.matches);
    media.addEventListener("change", update);
    return () => media.removeEventListener("change", update);
  }, []);
  const filtersAvailable = viewById(location.value.view).filters !== false;
  const filtersOpen = filtersAvailable && (inventoryFilters.value.panelOpen ?? !compact);
  return html`
    <${TopBar} compact=${compact} filtersAvailable=${filtersAvailable} filtersOpen=${filtersOpen} />
    <${Content} compact=${compact} filtersOpen=${filtersOpen} />
    <${CommandPalette} />
  `;
}

function bindShortcuts() {
  document.addEventListener("keydown", (event) => {
    if (matchesCommandKey(event) && event.key.toLowerCase() === "k") {
      event.preventDefault();
      openPalette();
    }
  });
}

startColorScheme();
startRouter();
bindShortcuts();
render(html`<${App} />`, document.getElementById("root"));
connect();

if (!location.value.found) {
  navigate("/routing", { replace: true });
}
