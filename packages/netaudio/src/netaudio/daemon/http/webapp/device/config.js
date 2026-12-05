import { DeviceControls } from "./controls.js";
import { performanceOperationWritable } from "./availability.js";
import { sampleRatePullupChoices } from "../core-metadata.js";
import { api } from "../api.js";
import { AsyncButton, FieldRow, Panel } from "../components.js";
import * as format from "../format.js";
import { t } from "../i18n.js";
import { html, useRef, useState } from "../lib/preact.js";
import { deviceRequestName, devices, recordDeviceRename } from "../store.js";
import {
  operationWritable,
} from "./availability.js";
import { useClockRefresh } from "./clock-refresh.js";
import { isEnrolled } from "./managed.js";

function RenameControl({ device, requestName }) {
  const input = useRef(null);
  return html`
    <${FieldRow} label=${t("Device name")}>
      <input
        key=${`rename-${requestName}`}
        ref=${input}
        type="text"
        size="28"
        aria-label=${t("Device name")}
        defaultValue=${device.name}
      />
      <${AsyncButton}
        variant="primary"
        small
        description=${device.name ? t("rename {device}", { device: device.name }) : t("rename device")}
        onRun=${() => {
          recordDeviceRename(device.name, device);
          return api.renameDevice(requestName, input.current.value);
        }}
      >
        ${t("Apply")}
      <//>
    <//>
  `;
}

function SampleRateControl({ device, requestName }) {
  const select = useRef(null);
  const [pending, setPending] = useState(null);
  const supported = device.supported_sample_rates_hz || [];
  const writable = operationWritable(device, "sample_rate");
  const apply = async () => {
    setPending(null);
    const rate = Number(select.current.value);
    try {
      return await api.setSampleRate(requestName, rate, false);
    } catch (error) {
      const preflight = error.payload?.preflight;
      if (
        error.status !== 409 ||
        preflight?.requires_destructive_confirmation !== true ||
        preflight?.is_classified !== true ||
        preflight?.topology_characterized !== true ||
        preflight?.target_sample_rate_hertz !== rate
      )
        throw error;
      setPending({
        requestName,
        rate,
        losses: preflight.destructive_transmitter_membership_loss,
      });
    }
  };
  if (!writable || !supported.length) {
    if (device.sample_rate_hz == null) return null;
    return html`<${FieldRow} label=${t("Sample rate")}>
      <span>${format.sampleRate(device.sample_rate_hz)}</span>
    <//>`;
  }
  return html`
    <${FieldRow} label=${t("Sample rate")}>
      <select
        key=${`sample-rate-${requestName}`}
        ref=${select}
        aria-label=${t("Sample rate")}
        onChange=${() => setPending(null)}
      >
        ${supported.map(
          (value) =>
            html`<option
              key=${value}
              value=${value}
              selected=${Number(value) === Number(device.sample_rate_hz)}
            >
              ${format.sampleRate(value)}
            </option>`,
        )}
      </select>
      <${AsyncButton}
        variant="primary"
        small
        description=${device.name ? t("set sample rate on {device}", { device: device.name }) : t("set sample rate on device")}
        onRun=${apply}
      >
        ${t("Apply")}
      <//>
      ${
        pending?.requestName === requestName
          ? html`
              <div class="flex flex-col gap-2" role="alert">
                <span
                  >${t("Changing to {rate} removes these transmitter channels from existing flows:", { rate: format.sampleRate(pending.rate) })}</span
                >
                <ul>
                  ${pending.losses.map((loss) => html`<li>${t("Flow {flow}: channels {channels}", { flow: loss.flow_number, channels: loss.removed_channel_members.join(", ") })}</li>`)}
                </ul>
                <${AsyncButton}
                  small
                  variant="danger"
                  description=${device.name ? t("change sample rate and remove flow channels on {device}", { device: device.name }) : t("change sample rate and remove flow channels on device")}
                  onRun=${async () => {
                    const result = await api.setSampleRate(
                      requestName,
                      pending.rate,
                      true,
                    );
                    setPending(null);
                    return result;
                  }}
                  >${t("Change rate and remove channels")}<//
                >
                <button
                  type="button"
                  class="btn btn-sm"
                  onClick=${() => setPending(null)}
                >
                  ${t("Cancel")}
                <//>
              </div>
            `
          : null
      }
    <//>
  `;
}

function EncodingControl({ device, requestName }) {
  const select = useRef(null);
  const supported = device.supported_encodings || [];
  const writable = operationWritable(device, "encoding");
  if (!writable || !supported.length) {
    if (!device.encoding) return null;
    return html`<${FieldRow} label=${t("Encoding")}>
      <span>PCM ${device.encoding}</span>
    <//>`;
  }
  return html`
    <${FieldRow} label=${t("Encoding")}>
      <select
        key=${`encoding-${requestName}`}
        ref=${select}
        aria-label=${t("Encoding")}
      >
        ${supported.map(
          (value) =>
            html`<option
              key=${value}
              value=${value}
              selected=${Number(value) === Number(device.encoding)}
            >
              PCM ${value}
            </option>`,
        )}
      </select>
      <${AsyncButton}
        variant="primary"
        small
        description=${device.name ? t("set encoding on {device}", { device: device.name }) : t("set encoding on device")}
        onRun=${() => api.setEncoding(requestName, Number(select.current.value))}
      >
        ${t("Apply")}
      <//>
    <//>
  `;
}

function PullupControl({ device, requestName }) {
  const select = useRef(null);
  const labels = new Map(
    sampleRatePullupChoices.map(({ value, label }) => [
      value,
      t(label.charAt(0).toUpperCase() + label.slice(1)),
    ]),
  );
  const supported = (
    device.supported_sample_rate_pullup_raw_values || []
  ).filter((value) => labels.has(value));
  const writable = operationWritable(device, "sample_rate_pullup");
  if (!writable || !supported.length) {
    const current = labels.get(Number(device.sample_rate_pullup_raw_value));
    if (!current) return null;
    return html`<${FieldRow} label=${t("Sample rate pull-up")}>
      <span>${current}</span>
    <//>`;
  }
  return html`
    <${FieldRow} label=${t("Sample rate pull-up")}>
      <select key=${`pullup-${requestName}`} ref=${select}>
        ${supported.map(
          (value) =>
            html`<option
              key=${value}
              value=${value}
              selected=${Number(value) === Number(device.sample_rate_pullup_raw_value)}
            >
              ${labels.get(value)}
            </option>`,
        )}
      </select>
      <${AsyncButton}
        variant="primary"
        small
        description=${device.name ? t("set sample rate pull-up on {device}", { device: device.name }) : t("set sample rate pull-up on device")}
        onRun=${() => api.setSampleRatePullup(requestName, Number(select.current.value))}
      >
        ${t("Apply")}
      <//>
    <//>
  `;
}

const EXTENDED_CLOCK_FIELDS = [
  ["follower_only", t("Follower only"), null],
  ["ptpv2_domain", t("PTPv2 domain"), 255],
  ["ptpv2_priority1", t("PTPv2 priority 1"), 255],
  ["ptpv2_priority2", t("PTPv2 priority 2"), 255],
  ["multicast_dscp", t("Multicast DSCP"), 63],
];

const PORT_CLOCK_FIELDS = [
  ["ttl", t("Multicast TTL"), 0, 255],
  ["sync_interval", t("Sync interval (log seconds)"), -128, 127],
  ["announce_interval", t("Announce interval (log seconds)"), -128, 127],
  ["delay_request_interval", t("Delay-request interval (log seconds)"), -128, 127],
  ["peer_delay_interval", t("Peer-delay interval (log seconds)"), -128, 127],
];

// The aggregate PTPv1 unicast setting, or, when the device reports none (some
// devices leave it unset because a disabled unicast port has no value), the
// value every PTPv1 port that reports one agrees on.
function ptpv1UnicastCurrent(clock) {
  if (typeof clock?.aggregate_ptpv1_unicast_delay_requests === "boolean")
    return clock.aggregate_ptpv1_unicast_delay_requests;
  const values = (clock?.clock_port_records || [])
    .filter((port) => port.ptp_version === 1 && typeof port.unicast_delay_requests === "boolean")
    .map((port) => port.unicast_delay_requests);
  return values.length && values.every((value) => value === values[0]) ? values[0] : null;
}

// The first option keeps the device's setting. When that setting is known it is
// shown there ("On (current)"), and only the other value is offered as a change.
function OnOffSelect({ reference, onChange, label, current }) {
  const known = typeof current === "boolean";
  return html`<select ref=${reference} aria-label=${label} onChange=${onChange}>
    <option value="keep">${known ? t("{value} (current)", { value: current ? t("On") : t("Off") }) : t("Keep current setting")}</option>
    ${known && current ? null : html`<option value="true">${t("On")}</option>`}
    ${known && !current ? null : html`<option value="false">${t("Off")}</option>`}
  </select>`;
}

function ClockingControls({ device, requestName }) {
  const preferred = useRef(null);
  const source = useRef(null);
  const subdomain = useRef(null);
  const unicast = useRef(null);
  const ptpv2 = useRef(null);
  const ptpv2Unicast = useRef(null);
  const [extended, setExtended] = useState({});
  const [portChanges, setPortChanges] = useState({});
  const allowed = device.clock_control_availability || {};
  const fresh = format.clockStatusFresh(device);
  const managed = isEnrolled(device);
  useClockRefresh(device, requestName);
  if (managed) {
    return html`<${Panel} title=${t("Clocking")}>
      <${FieldRow} label=${t("Preferred leader")}>
        <${AsyncButton}
          small
          description=${device.name ? t("prefer {device} as clock leader", { device: device.name }) : t("prefer device as clock leader")}
          onRun=${() => api.setPreferredLeader(requestName, true)}
          >${t("On")}<//
        >
        <${AsyncButton}
          small
          description=${device.name ? t("clear the clock leader preference on {device}", { device: device.name }) : t("clear the clock leader preference on device")}
          onRun=${() => api.setPreferredLeader(requestName, false)}
          >${t("Off")}<//
        >
      <//>
    <//>`;
  }
  if (!fresh) return null;
  const sourceChoices = device.clock_source_choices || [];
  const preferredAllowed = allowed.preferred_leader === true;
  const sourceAllowed = allowed.clock_source === true && sourceChoices.length > 0;
  const currentSource = sourceChoices.find((choice) => choice.code === device.clock_source_code);
  const named = allowed.subdomain === true;
  const perPort = allowed.aggregate_ptpv1_unicast_delay_requests === true;
  const unicastAllowed = perPort || allowed.global_unicast_delay_requests === true;
  const ptpv2Allowed = allowed.ptpv2_enabled === true && device.clock_status?.ptpv2_enabled != null;
  const ptpv2UnicastAllowed = allowed.aggregate_ptpv2_unicast_delay_requests === true
    && typeof device.clock_status?.aggregate_ptpv2_unicast_delay_requests === "boolean";
  const extendedFields = EXTENDED_CLOCK_FIELDS.filter(
    ([name]) => allowed[name] === true && device.clock_status?.[name] != null,
  );
  const ports = allowed.ports === true
    ? (device.clock_status?.extended_ports || []).filter((port) => port.port_id >= 1 && port.port_id <= 64)
    : [];
  if (!preferredAllowed && !sourceAllowed && !named && !unicastAllowed && !ptpv2Allowed && !ptpv2UnicastAllowed && !extendedFields.length && !ports.length) {
    return null;
  }
  const apply = async () => {
    const changes = Object.fromEntries(Object.entries(extended).filter(([name]) => allowed[name] === true));
    if (ports.length) {
      const changedPorts = Object.entries(portChanges).map(([port_id, fields]) => ({
        port_id: Number(port_id),
        ...Object.fromEntries(Object.entries(fields).filter(([, value]) => value != null)),
      })).filter((port) => Object.keys(port).length > 1);
      if (changedPorts.length) changes.ports = changedPorts;
    }
    if (preferredAllowed && preferred.current?.value !== "keep")
      changes.preferred_leader = preferred.current.value === "true";
    if (sourceAllowed && source.current?.value !== "keep")
      changes.clock_source = Number(source.current.value);
    const currentSubdomain = device.clock_subdomain_presentation?.text ?? "";
    if (named && subdomain.current && subdomain.current.value !== currentSubdomain)
      changes.subdomain = subdomain.current.value;
    if (unicastAllowed && unicast.current?.value !== "keep")
      changes[
        perPort
          ? "aggregate_ptpv1_unicast_delay_requests"
          : "global_unicast_delay_requests"
      ] = unicast.current.value === "true";
    if (ptpv2Allowed && ptpv2.current?.value !== "keep")
      changes.ptpv2_enabled = ptpv2.current.value === "true";
    if (ptpv2UnicastAllowed && ptpv2Unicast.current?.value !== "keep")
      changes.aggregate_ptpv2_unicast_delay_requests = ptpv2Unicast.current.value === "true";
    return api.setClockConfiguration(requestName, changes);
  };
  return html`
    <${Panel} title=${t("Clocking")}>
      ${preferredAllowed ? html`<${FieldRow} label=${t("Preferred leader")}><${OnOffSelect} reference=${preferred} label=${t("Preferred leader")} current=${device.clock_status?.preferred_leader ?? device.preferred_leader} /><//>` : null}
      ${sourceAllowed ? html`<${FieldRow} label=${t("Clock source")}>
        <select ref=${source} aria-label=${t("Clock source")}>
          ${currentSource
            ? html`<option value="keep">${t("{value} (current)", { value: format.stateLabel(currentSource.label) })}</option>`
            : html`<option value="keep">${t("Keep current setting")}</option>`}
          ${sourceChoices.filter((choice) => choice !== currentSource).map((choice) => html`<option value=${choice.code}>${format.stateLabel(choice.label)}</option>`)}
        </select>
      <//>` : null}
      ${named ? html`<${FieldRow} label=${t("Clock subdomain")}>
        <input ref=${subdomain} aria-label=${t("Clock subdomain")} defaultValue=${device.clock_subdomain_presentation?.text ?? ""} />
      <//>` : null}
      ${unicastAllowed ? html`<${FieldRow} label=${perPort ? t("PTPv1 unicast delay requests") : t("Unicast delay requests")}>
        <${OnOffSelect} reference=${unicast} label=${perPort ? t("PTPv1 unicast delay requests") : t("Unicast delay requests")}
          current=${perPort ? ptpv1UnicastCurrent(device.clock_status) : device.clock_status?.global_unicast_delay_requests} />
      <//>` : null}
      ${ptpv2Allowed ? html`<${FieldRow} label=${t("PTPv2 multicast")}>
        <${OnOffSelect} reference=${ptpv2} label=${t("PTPv2 multicast")} current=${device.clock_status.ptpv2_enabled} />
      <//>` : null}
      ${ptpv2UnicastAllowed ? html`<${FieldRow} label=${t("PTPv2 unicast delay requests")}>
        <${OnOffSelect} reference=${ptpv2Unicast} label=${t("PTPv2 unicast delay requests")}
          current=${device.clock_status.aggregate_ptpv2_unicast_delay_requests} />
      <//>` : null}
      ${extendedFields.length || ports.length ? html`<details><summary>${t("Advanced clock settings")}</summary>
        ${extendedFields.map(([name, label, maximum]) => html`<${FieldRow} label=${label}>
          ${maximum == null
            ? html`<${OnOffSelect} label=${label} current=${device.clock_status[name]} onChange=${(event) => setExtended({ ...extended, [name]: event.target.value === "keep" ? null : event.target.value === "true" })} />`
            : html`<input type="number" aria-label=${label} min="0" max=${maximum} step="1" defaultValue=${device.clock_status[name]}
                onChange=${(event) => setExtended({ ...extended, [name]: event.target.value === "" ? null : Number(event.target.value) })} />`}
        <//>`)}
        ${ports.map((port) => html`
          <fieldset><legend>${t("Port {port}", { port: port.port_id })}</legend>
            ${PORT_CLOCK_FIELDS.filter(([name]) => port[name] != null).map(([name, label, minimum, maximum]) => html`
              <${FieldRow} label=${label}><input type="number" aria-label=${t("Port {port} {setting}", { port: port.port_id, setting: label })} min=${minimum} max=${maximum} step="1" defaultValue=${port[name]}
                onChange=${(event) => setPortChanges({ ...portChanges, [port.port_id]: {
                  ...portChanges[port.port_id], [name]: event.target.value === "" ? null : Number(event.target.value),
                } })} /><//>`)}
            ${port.follower_only != null ? html`<${FieldRow} label=${t("Follower only")}><${OnOffSelect}
              label=${t("Port {port} follower only", { port: port.port_id })}
              current=${port.follower_only}
              onChange=${(event) => setPortChanges({ ...portChanges, [port.port_id]: {
                ...portChanges[port.port_id], follower_only: event.target.value === "keep" ? null : event.target.value === "true",
              } })} /><//>` : null}
          </fieldset>`)}
      </details>` : null}
      <${AsyncButton}
        variant="primary"
        small
        description=${device.name ? t("apply clock settings on {device}", { device: device.name }) : t("apply clock settings on device")}
        onRun=${apply}
        >${t("Apply clock settings")}<//
      >
    <//>
  `;
}


export function DeviceConfigSection({ device }) {
  const requestName = deviceRequestName(device);
  const identifyWritable = operationWritable(device, "identify");
  return html`
    <div class="flex flex-col gap-4">
      <${Panel}
        title=${t("Device config")}
        headerActions=${html`
          <${AsyncButton}
            small
            description=${device.name ? t("refresh settings for {device}", { device: device.name }) : t("refresh settings for device")}
            onRun=${() => api.refresh(requestName)}
            >${t("Refresh settings")}<//
          >
          ${
            identifyWritable
              ? html`<${AsyncButton}
                  small
                  description=${device.name ? t("identify {device}", { device: device.name }) : t("identify device")}
                  onRun=${() => api.identify(requestName)}
                  >${t("Identify")}<//
                >`
              : null
          }
          <${AsyncButton}
            small
            variant="danger"
            description=${device.name ? t("reboot {device}", { device: device.name }) : t("reboot device")}
            onRun=${() => api.reboot(requestName)}
            >${t("Reboot")}<//
          >
        `}
      >
        <${RenameControl} device=${device} requestName=${requestName} />
        <${SampleRateControl} device=${device} requestName=${requestName} />
        <${EncodingControl} device=${device} requestName=${requestName} />
        ${flowPerformanceLatencyWritable(device) ? null : html`<${LatencyControl} device=${device} />`}
        <${PullupControl} device=${device} requestName=${requestName} />
      <//>
      <${ClockingControls} device=${device} requestName=${requestName} />
      <${PerformanceControls} device=${device} requestName=${requestName} />
      <${DeviceControls} device=${device} />
    </div>
  `;
}

const FLOW_PERFORMANCE_DOCUMENTATION = "https://github.com/BRCook/netaudio/blob/master/docs/flow-performance.md";

// One row per group of flows. Property ids are the keys of the device's
// performance_settings (decimal) and settings_inline_values (hexadecimal):
// latency in nanoseconds, frames per packet, the frames-per-packet range, and
// for received flows the channels in each unicast flow.
const FLOW_PERFORMANCE_ROWS = [
  {
    id: "multicast",
    label: () => t("Multicast, sent"),
    latencyHint: () => t("Sent with each multicast flow from this device."),
    framesHint: () => t("Frames in each packet of the multicast flows this device sends."),
    operation: "transmit_flow_performance",
    latencyProperty: "33284",
    framesProperty: "528",
    framesMinimumProperty: "0x0213",
    framesMaximumProperty: "0x0212",
    apply: (device, latency, frames) => api.setTransmitFlowPerformance(device, latency, frames),
  },
  {
    id: "unicast",
    label: () => t("Unicast, sent"),
    latencyHint: () => t("The lowest latency a receiver can use for this device's unicast flows."),
    framesHint: () => t("The fewest frames per packet a receiver can use for this device's unicast flows."),
    operation: "unicast_performance",
    latencyProperty: "33285",
    framesProperty: "529",
    apply: (device, latency, frames) => api.setUnicastPerformance(device, latency, frames),
  },
  {
    id: "receive",
    label: () => t("Receive"),
    latencyHint: () => t("How long this device waits before playing received audio. A sender's higher unicast latency takes precedence."),
    framesHint: () => t("Frames per packet for the unicast flows this device receives, rounded down to a power of two. A sender's higher unicast value takes precedence."),
    operation: "receive_flow_performance",
    latencyProperty: "33537",
    framesProperty: "784",
    framesMinimumProperty: "0x0311",
    framesMaximumProperty: "0x0312",
    apply: (device, latency, frames) => api.setReceiveFlowPerformance(device, latency, frames),
    channels: {
      operation: "receive_flow_default_slots",
      property: "771",
      hint: () => t("Channels in each unicast flow this device receives. Applies when subscriptions are made again."),
      apply: (device, channels) => api.setReceiveFlowDefaultSlots(device, channels),
    },
  },
];

// Devices with a writable unicast or receive latency set latency in the flow
// performance table; Device latency is shown only for the others.
function flowPerformanceLatencyWritable(device) {
  return (
    performanceOperationWritable(device, "unicast_performance") ||
    performanceOperationWritable(device, "receive_flow_performance")
  );
}

// Unicast flows keep the settings they were made with. Rebuilding removes and
// remakes every subscription this device receives, and every subscription
// other devices have to its channels. Only subscriptions to known devices are
// remade.
async function rebuildFlows(device) {
  const inventory = Object.values(devices.value);
  const known = new Set(inventory.map((entry) => entry.name).filter(Boolean));
  const plans = inventory
    .map((receiver) => ({
      receiver,
      routes: (receiver.subscriptions || [])
        .filter((entry) => entry.tx_device && entry.tx_channel && known.has(entry.tx_device))
        .filter((entry) => receiver.name === device.name || entry.tx_device === device.name)
        .map((entry) => ({ rx_channel: entry.rx_channel_number, tx_channel: entry.tx_channel, tx_device: entry.tx_device })),
    }))
    .filter((plan) => plan.routes.length);
  if (!plans.length) throw new Error(t("No subscriptions go to or from this device."));
  const describe = (receiver, routes) => routes.map((route) => `${route.tx_channel}@${route.tx_device} → ${route.rx_channel}@${receiver.name}`);
  const untouched = [];
  const missing = [];
  for (const { receiver, routes } of plans) {
    const rxDevice = deviceRequestName(receiver);
    try {
      await api.unsubscribe({ rx_device: rxDevice, rx_channels: routes.map((route) => route.rx_channel) });
    } catch {
      untouched.push(...describe(receiver, routes));
      continue;
    }
    try {
      await api.subscribe({ rx_device: rxDevice, subscriptions: routes });
    } catch {
      missing.push(...describe(receiver, routes));
    }
  }
  if (missing.length) throw new Error(t("These subscriptions were removed but couldn't be made again: {routes}", { routes: missing.join(", ") }));
  if (untouched.length) throw new Error(t("These subscriptions weren't rebuilt: {routes}", { routes: untouched.join(", ") }));
}

function PerformanceControls({ device, requestName }) {
  const rows = FLOW_PERFORMANCE_ROWS.filter(
    (row) =>
      performanceOperationWritable(device, row.operation) ||
      (row.channels && performanceOperationWritable(device, row.channels.operation)),
  );
  const [typed, setTyped] = useState({});
  const onTyped = (rowId, field, value) => setTyped((previous) => ({ ...previous, [`${rowId}.${field}`]: value }));
  if (!rows.length) return null;
  return html`
    <${Panel}
      title=${t("Flow performance")}
      headerActions=${html`
        <${AsyncButton}
          small
          title=${t("Removes and remakes every subscription to and from this device, so its unicast flows use the current settings. Audio on those channels stops for a moment.")}
          description=${device.name ? t("rebuild flows on {device}", { device: device.name }) : t("rebuild flows on device")}
          onRun=${() => rebuildFlows(device)}
          >${t("Rebuild flows")}<//
        >
        <a class="btn btn-sm btn-ghost" href=${FLOW_PERFORMANCE_DOCUMENTATION} target="_blank" rel="noopener">${t("Help")}</a>
      `}
    >
      <div class="table-wrapper">
        <table class="data flow-performance">
          <thead>
            <tr>
              <th>${t("Flows")}</th>
              <th>${t("Latency (ms)")}</th>
              <th>${t("Frames per packet")}</th>
              <th>${t("Channels per unicast flow")}</th>
              <th></th>
            </tr>
          </thead>
          <tbody>
            ${rows.map((row) => html`<${PerformanceRow} key=${row.id} device=${device} requestName=${requestName} row=${row} onTyped=${onTyped} />`)}
          </tbody>
        </table>
      </div>
      <${PerformanceStats} device=${device} rows=${rows} typed=${typed} />
    <//>
  `;
}

// Header sizes for a native Dante audio packet: the 9-byte Dante audio header,
// UDP, IPv4, and the Ethernet header with its frame check sequence.
const DANTE_AUDIO_HEADER_BYTES = 9;
const UDP_HEADER_BYTES = 8;
const IP_HEADER_BYTES = 20;
const ETHERNET_FRAME_OVERHEAD_BYTES = 18;
const MTU_BYTES = 1500;
const MTU_WARNING_BYTES = 1400;

export function flowStats({ channels, framesPerPacket, sampleRate, bitsPerSample }) {
  if (!(framesPerPacket > 0) || !(sampleRate > 0)) return null;
  const packetsPerSecond = sampleRate / framesPerPacket;
  const stats = {
    delayMilliseconds: (framesPerPacket / sampleRate) * 1000,
    packetsPerSecond,
    packetBytes: null,
    megabitsPerSecond: null,
  };
  if (channels > 0 && bitsPerSample > 0) {
    const audioBytes = channels * (bitsPerSample / 8) * framesPerPacket;
    stats.packetBytes = audioBytes + DANTE_AUDIO_HEADER_BYTES + UDP_HEADER_BYTES + IP_HEADER_BYTES;
    stats.megabitsPerSecond = ((stats.packetBytes + ETHERNET_FRAME_OVERHEAD_BYTES) * packetsPerSecond * 8) / 1e6;
  }
  return stats;
}

function typedNumber(typed, key, current) {
  const value = typed[key];
  if (value === undefined || value === "") return current;
  const number = Number(value);
  return Number.isFinite(number) ? number : null;
}

function multicastChannelCounts(device) {
  const flows = Array.isArray(device.transmitter_flows) ? device.transmitter_flows : [];
  const counts = flows
    .filter((flow) => String(flow.flow_type || "").toLowerCase() === "multicast")
    .map((flow) => flow.channel_slot_count ?? flow.transmitter_channel_ids_by_slot?.length)
    .filter((count) => Number.isInteger(count) && count > 0);
  return [...new Set(counts)].sort((first, second) => first - second);
}

function PerformanceStats({ device, rows, typed }) {
  const sampleRate = Number(device.sample_rate_hz);
  const bitsPerSample = Number(device.encoding);
  if (!(sampleRate > 0)) return null;
  const stored = device.performance_settings || {};
  const lines = [];
  for (const row of rows) {
    if (row.id === "unicast") continue;
    const framesPerPacket = typedNumber(typed, `${row.id}.frames`, storedNumber(stored, row.framesProperty));
    if (row.id === "receive") {
      // Unicast flows use the receiver's value rounded down to a power of two.
      const channels = typedNumber(typed, `${row.id}.channels`, storedNumber(stored, row.channels.property));
      const used = framesPerPacket >= 1 ? 2 ** Math.floor(Math.log2(framesPerPacket)) : null;
      lines.push({ key: row.id, label: row.label(), channels, requested: framesPerPacket, used, stats: flowStats({ channels, framesPerPacket: used, sampleRate, bitsPerSample }) });
    } else {
      const counts = multicastChannelCounts(device);
      for (const channels of counts.length ? counts : [null]) {
        lines.push({ key: `${row.id}-${channels}`, label: row.label(), channels, requested: framesPerPacket, used: framesPerPacket, stats: flowStats({ channels, framesPerPacket, sampleRate, bitsPerSample }) });
      }
    }
  }
  const shown = lines.filter((line) => line.stats);
  if (!shown.length) return null;
  const number = (value, digits) => value.toLocaleString(undefined, { maximumFractionDigits: digits });
  return html`
    <h3 class="text-sm font-semibold mt-4">${t("Stats")}</h3>
    <div class="table-wrapper">
      <table class="data flow-performance-stats">
        <thead>
          <tr>
            <th>${t("Flows")}</th>
            <th>${t("Channels")}</th>
            <th>${t("Frames per packet")}</th>
            <th>${t("Packetization delay")}</th>
            <th>${t("Packets per second, per flow")}</th>
            <th>${t("Packet size, per flow")}</th>
            <th>${t("Mbit/s per flow")}</th>
          </tr>
        </thead>
        <tbody>
          ${shown.map(({ key, label, channels, requested, used, stats }) => {
            const over = stats.packetBytes !== null && stats.packetBytes > MTU_BYTES;
            const near = stats.packetBytes !== null && !over && stats.packetBytes > MTU_WARNING_BYTES;
            return html`<tr key=${key}>
              <th scope="row">${label}</th>
              <td>${channels ?? "–"}</td>
              <td>${requested === used ? used : `${requested} → ${used}`}</td>
              <td>${number(stats.delayMilliseconds, 2)} ms</td>
              <td>${number(stats.packetsPerSecond, 0)}</td>
              <td class=${over || near ? "text-error font-semibold" : ""}>
                ${stats.packetBytes === null ? "–" : `${number(stats.packetBytes, 0)} B`}
                ${over ? html`<div class="text-xs">${t("Over the {limit}-byte MTU", { limit: number(MTU_BYTES, 0) })}</div>` : null}
                ${near ? html`<div class="text-xs">${t("Close to the {limit}-byte MTU", { limit: number(MTU_BYTES, 0) })}</div>` : null}
              </td>
              <td>${stats.megabitsPerSecond === null ? "–" : number(stats.megabitsPerSecond, 1)}</td>
            </tr>`;
          })}
        </tbody>
      </table>
    </div>
  `;
}

function storedNumber(values, property) {
  return Number.isFinite(values?.[property]) ? values[property] : null;
}

function PerformanceInput({ inputRef, current, minimum, maximum, step, label, hint, disabled, onInput }) {
  // The field starts at the device's current value and keeps what is typed
  // while the page refreshes; the line below it always shows the device's value.
  return html`
    <input
      ref=${inputRef}
      class="w-24"
      type="number"
      step=${step}
      min=${minimum ?? undefined}
      max=${maximum ?? undefined}
      defaultValue=${current ?? ""}
      disabled=${disabled}
      aria-label=${label}
      title=${hint}
      onInput=${(event) => onInput?.(event.currentTarget.value)}
    />
    <div class="text-xs opacity-70">
      ${current === null ? "" : t("Now {value}", { value: current })}
      ${minimum !== null && maximum !== null ? ` · ${minimum}–${maximum}` : ""}
    </div>
  `;
}

function PerformanceRow({ device, requestName, row, onTyped }) {
  const latency = useRef(null);
  const frames = useRef(null);
  const channels = useRef(null);
  const stored = device.performance_settings || {};
  const inline = device.settings_inline_values || {};
  const label = row.label();
  const writable = performanceOperationWritable(device, row.operation);
  const channelsWritable = Boolean(row.channels) && performanceOperationWritable(device, row.channels.operation);
  const currentLatency = storedNumber(stored, row.latencyProperty) === null ? null : stored[row.latencyProperty] / 1000000;
  const currentFrames = storedNumber(stored, row.framesProperty);
  const currentChannels = row.channels ? storedNumber(stored, row.channels.property) : null;
  const latencyMinimum = Number.isFinite(device.min_latency_ms) ? device.min_latency_ms : null;
  const latencyMaximum = Number.isFinite(device.max_latency_ms) ? Math.round(device.max_latency_ms * 100) / 100 : null;
  const framesMinimum = Number.isInteger(inline[row.framesMinimumProperty]) ? inline[row.framesMinimumProperty] : null;
  const framesMaximum = Number.isInteger(inline[row.framesMaximumProperty]) ? inline[row.framesMaximumProperty] : null;

  const apply = async () => {
    let result = null;
    if (writable) {
      const latencyMilliseconds = Number(latency.current?.value);
      const framesPerPacket = Number(frames.current?.value);
      if (!Number.isFinite(latencyMilliseconds) || latencyMilliseconds <= 0 || !Number.isInteger(framesPerPacket) || framesPerPacket < 1) {
        throw new Error(t("Enter a latency in milliseconds and a whole number of frames per packet."));
      }
      if ((latencyMinimum !== null && latencyMilliseconds < latencyMinimum) || (latencyMaximum !== null && latencyMilliseconds > latencyMaximum)) {
        throw new Error(t("Latency must be between {minimum} and {maximum} ms.", { minimum: latencyMinimum, maximum: latencyMaximum }));
      }
      if ((framesMinimum !== null && framesPerPacket < framesMinimum) || (framesMaximum !== null && framesPerPacket > framesMaximum)) {
        throw new Error(t("This device accepts {minimum} to {maximum} frames per packet.", { minimum: framesMinimum, maximum: framesMaximum }));
      }
      result = await row.apply(requestName, Math.round(latencyMilliseconds * 1000), framesPerPacket);
    }
    if (channelsWritable) {
      const channelCount = Number(channels.current?.value);
      if (!Number.isInteger(channelCount) || channelCount < 1) {
        throw new Error(t("Enter a whole number of channels per unicast flow."));
      }
      if (channelCount !== currentChannels) {
        result = await row.channels.apply(requestName, channelCount);
      }
    }
    return result;
  };

  return html`
    <tr>
      <th scope="row">${label}</th>
      <td>
        <${PerformanceInput}
          inputRef=${latency}
          current=${currentLatency}
          minimum=${latencyMinimum}
          maximum=${latencyMaximum}
          step="0.01"
          label=${t("{setting} latency", { setting: label })}
          hint=${row.latencyHint()}
          disabled=${!writable}
        />
      </td>
      <td>
        <${PerformanceInput}
          inputRef=${frames}
          current=${currentFrames}
          minimum=${framesMinimum}
          maximum=${framesMaximum}
          step="1"
          label=${t("{setting} frames per packet", { setting: label })}
          hint=${row.framesHint()}
          disabled=${!writable}
          onInput=${(value) => onTyped(row.id, "frames", value)}
        />
      </td>
      <td>
        ${row.channels
          ? html`<${PerformanceInput}
              inputRef=${channels}
              current=${currentChannels}
              minimum=${1}
              maximum=${null}
              step="1"
              label=${t("Channels per unicast flow")}
              hint=${row.channels.hint()}
              disabled=${!channelsWritable}
              onInput=${(value) => onTyped(row.id, "channels", value)}
            />`
          : null}
      </td>
      <td>
        <${AsyncButton}
          variant="primary"
          small
          description=${t("apply {setting} performance on {device}", { setting: label, device: device.name || requestName })}
          onRun=${apply}
          >${t("Apply")}<//>
      </td>
    </tr>
  `;
}

function LatencyControl({ device }) {
  const requestName = deviceRequestName(device);
  const control = useRef(null);
  const customInput = useRef(null);
  const [custom, setCustom] = useState(false);
  const minimum = device.min_latency_ms;
  const maximum = device.max_latency_ms;
  const hasRange =
    Number.isFinite(minimum) &&
    Number.isFinite(maximum) &&
    minimum >= 0 &&
    maximum >= minimum;
  const values = new Set(
    (device.standard_latency_choices_ms || []).map(Number),
  );
  for (const candidate of [
    device.latency_ms,
    device.configured_latency_ms,
    device.default_latency_ms,
  ]) {
    if (candidate !== null && candidate !== undefined) {
      values.add(Number(candidate));
    }
  }
  const choices = [...values].sort((first, second) => first - second);
  const current = device.configured_latency_ms ?? device.latency_ms;
  if (!choices.length && !hasRange) return null;
  return html`
    <${FieldRow} label=${t("Device latency (receive and unicast)")}>
      ${
        choices.length
          ? html`<select
              key=${`latency-${requestName}`}
              ref=${control}
              aria-label=${t("Device latency (receive and unicast)")}
              onChange=${(event) => setCustom(event.currentTarget.value === "custom")}
            >
              ${choices.map(
                (value) =>
                  html`<option
                    key=${value}
                    value=${value}
                    selected=${Number(value) === Number(current)}
                  >
                    ${value} ms
                  </option>`,
              )}
              ${hasRange ? html`<option value="custom">${t("Custom…")}</option>` : null}
            </select>`
          : null
      }
      ${
        custom || !choices.length
          ? html`
              <input
                key=${`custom-latency-${requestName}`}
                ref=${customInput}
                aria-label=${t("Custom latency in milliseconds")}
                type="number"
                min=${minimum}
                max=${maximum}
                step="any"
                required
                defaultValue=${current ?? minimum}
              />
              <span>ms (${minimum}–${maximum})</span>
            `
          : null
      }
      <${AsyncButton}
        variant="primary"
        small
        description=${device.name ? t("set latency on {device}", { device: device.name }) : t("set latency on device")}
        onRun=${() => {
          const input =
            custom || !choices.length ? customInput.current : control.current;
          if (!input.checkValidity())
            throw new Error(t("Enter a latency from {minimum} to {maximum} ms", { minimum, maximum }));
          return api.setLatency(requestName, Number(input.value));
        }}
      >
        ${t("Apply")}
      <//>
    <//>
  `;
}
