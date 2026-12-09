import { api } from "../api.js";
import { APPEARANCES, appearance, setAppearance } from "../color-scheme.js";
import { Panel } from "../components.js";
import { LANGUAGES, languagePreference, setLanguagePreference, t } from "../i18n.js";
import { Icon } from "../icons.js";
import { html, useEffect, useState } from "../lib/preact.js";
import { backendSettings } from "../store.js";

function SettingsView() {
  const settings = backendSettings.value;
  const [editedPort, setPort] = useState(null);
  const port = editedPort ?? (settings ? String(settings.monitoring_port) : "");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    api.getSettings().then((result) => { if (active) backendSettings.value = result; })
      .catch((failure) => { if (active) setError(failure.message); });
    return () => { active = false; };
  }, []);
  const changed = settings && Number(port) !== settings.monitoring_port;
  return html`<div class="flex flex-col gap-6 w-full max-w-lg">
    <${UpdateNotice} />
    <${Panel} title=${t("Appearance")}>
      <div>
        <div class="join" role="group" aria-label=${t("Appearance")}>
          ${APPEARANCES.map(
            ([id, label]) => html`<button
              key=${id}
              type="button"
              class=${`btn btn-sm join-item${appearance.value === id ? " btn-primary" : ""}`}
              aria-pressed=${appearance.value === id ? "true" : "false"}
              onClick=${() => setAppearance(id)}
            >
              ${label}
            </button>`,
          )}
        </div>
      </div>
    <//>
    <${Panel} title=${t("Language")}>
      <select class="w-64" aria-label=${t("Language")} value=${languagePreference()} onChange=${(event) => setLanguagePreference(event.target.value)}>
        <option value="system">${t("System")}</option>
        ${LANGUAGES.map(([code, name]) => html`<option key=${code} value=${code} lang=${code}>${name}</option>`)}
      </select>
    <//>
    <${DanteInterfaceSetting} />
    <${Panel} title=${t("Metering")}>
      <form class="flex flex-col items-start gap-4" onSubmit=${async (event) => {
        event.preventDefault();
        if (busy || !changed) return;
        setBusy(true); setError("");
        try {
          backendSettings.value = await api.setMonitoringPort(Number(port));
          setPort(null);
        }
        catch (failure) { setError(failure.message); }
        finally { setBusy(false); }
      }}>
        <label class="flex flex-col gap-2">${t("UDP port")}<input class="w-32" type="number" min="1024" max="65535" required disabled=${busy || !settings} value=${port} onInput=${(event) => setPort(event.target.value)} /></label>
        ${Number(port) === 8751 ? html`<p class="text-sm text-warning" role="alert"><${Icon} name="warning" /> ${t("Dante Controller meters on UDP 8751. Use another port, such as 8752.")}</p>` : null}
        ${settings && settings.active_monitoring_port !== settings.monitoring_port ? html`<p class="text-sm" role="status">${settings.active_monitoring_port == null ? t("Not listening") : t("Currently listening on port {port}", { port: settings.active_monitoring_port })}</p>` : null}
        <button class="btn btn-sm btn-primary" type="submit" disabled=${busy || !changed}><${Icon} name="check" />${busy ? t("Saving…") : t("Save")}</button>
      </form>
      ${error ? html`<div class="alert alert-error mt-3" role="alert">${t(error)}</div>` : null}
    <//>
    <${LevelHistorySetting} settings=${settings} /></div>`;
}

// Shown while the daemon's daily check has found a newer release. Nothing shows when the check is off, hasn't
// found one, or the daemon doesn't offer /updates.
function UpdateNotice() {
  const [updates, setUpdates] = useState(null);
  useEffect(() => {
    let active = true;
    api.getUpdates().then((result) => { if (active) setUpdates(result); }).catch(() => {});
    return () => { active = false; };
  }, []);
  if (!updates || !updates.available) return null;
  return html`<div class="alert alert-info flex flex-col items-start gap-2" role="status">
    <p>${t("netaudio {latest} is available. This is {running}.", { latest: updates.latest, running: updates.running })}
      ${updates.url ? html` <a class="link" href=${updates.url} target="_blank" rel="noopener noreferrer">${t("Release notes")}</a>` : null}</p>
    <p>${t("Install it with:")} <code>sudo brcook-netaudio upgrade</code></p>
  </div>`;
}

// After a change, the daemon restarts its services on the new interface. The page asks for the setting again
// until the daemon answers.
const RESTART_POLL_MILLISECONDS = 1000;
const RESTART_POLL_ATTEMPTS = 20;

const wait = (milliseconds) => new Promise((resolve) => setTimeout(resolve, milliseconds));

function danteInterfaceStatus(current) {
  if (current.state === "watching") return t("Using {name} ({address})", { name: current.name, address: current.address });
  if (current.state === "waiting_for_address") return t("Waiting for an address on {name}", { name: current.name });
  return t("Using every interface");
}

function DanteInterfaceSetting() {
  const [current, setCurrent] = useState(null);
  const [edited, setEdited] = useState(null);
  const [busy, setBusy] = useState(false);
  const [restarting, setRestarting] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let active = true;
    api.getDanteInterface().then((result) => { if (active) setCurrent(result); })
      .catch((failure) => { if (active) setError(failure.message); });
    return () => { active = false; };
  }, []);
  // "Default" stands for the config file's interface, or every interface.
  const saved = current && (current.source === "preference" || current.source === "argument") ? current.name : "";
  const selected = edited ?? saved;
  const changed = current && selected !== saved;
  const save = async (event) => {
    event.preventDefault();
    if (busy || !changed) return;
    setBusy(true); setError("");
    try {
      await api.setDanteInterface(selected || null);
      setRestarting(true);
      for (let attempt = 0; attempt < RESTART_POLL_ATTEMPTS; attempt += 1) {
        await wait(RESTART_POLL_MILLISECONDS);
        try {
          setCurrent(await api.getDanteInterface());
          setEdited(null);
          return;
        } catch { /* The daemon is still restarting. */ }
      }
      setError(t("The daemon hasn't answered since the change. Reload the page in a moment."));
    }
    catch (failure) { setError(failure.message); }
    finally { setBusy(false); setRestarting(false); }
  };
  return html`<${Panel} title=${t("Dante interface")}>
    <form class="flex flex-col items-start gap-4" onSubmit=${save}>
      <label class="flex flex-col gap-2">${t("Interface")}
        <select class="w-64" disabled=${busy || !current || !current.changeable} value=${selected} onChange=${(event) => setEdited(event.target.value)}>
          <option value="">${t("Default")}</option>
          ${(current ? current.interfaces : []).map(({ name, addresses }) => html`<option key=${name} value=${name} disabled=${!addresses.length}>
            ${addresses.length ? `${name}: ${addresses.join(", ")}` : t("{name} (no IPv4 address)", { name })}
          </option>`)}
        </select>
      </label>
      <p class="text-sm opacity-70">${t("Default uses the interface in config.toml, or every interface if it names none.")}</p>
      ${current && !current.changeable ? html`<p class="text-sm" role="status">${t("Set by the --interface option.")}</p>` : null}
      ${current ? html`<p class="text-sm" role="status">${restarting ? t("Restarting…") : danteInterfaceStatus(current)}</p>` : null}
      <button class="btn btn-sm btn-primary" type="submit" disabled=${busy || !changed}><${Icon} name="check" />${busy ? t("Saving…") : t("Save")}</button>
    </form>
    ${error ? html`<div class="alert alert-error mt-3" role="alert">${t(error)}</div>` : null}
  <//>`;
}

function LevelHistorySetting({ settings }) {
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  if (!settings || typeof settings.level_history !== "boolean") return null;
  const toggle = async (enabled) => {
    setBusy(true); setError("");
    try { backendSettings.value = await api.setLevelHistory(enabled); }
    catch (failure) { setError(failure.message); }
    finally { setBusy(false); }
  };
  return html`<${Panel} title=${t("Signal history")}>
    <label class="flex items-center gap-3">
      <input
        type="checkbox"
        class="toggle"
        checked=${settings.level_history}
        disabled=${busy}
        onChange=${(event) => toggle(event.currentTarget.checked)}
      />
      ${t("Record signal level history to disk")}
    </label>
    <p class="text-sm opacity-70 mt-2">${t("Keeps each channel's level history across restarts. Turning it off saves CPU and disk writes; live meters are unaffected.")}</p>
    ${error ? html`<div class="alert alert-error mt-3" role="alert">${t(error)}</div>` : null}
  <//>`;
}

export const settingsView = { component: SettingsView, filters: false, id: "settings", label: t("Settings") };
