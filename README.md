# NetAudio — unofficial Dante Controller alternative

> [!NOTE]
> This is a fork of Chris Ritsen's [network-audio-controller](https://github.com/chris-ritsen/network-audio-controller), maintained for use with [Virgil](https://github.com/BRCook/dante-virgil) and [Headhunter](https://github.com/BRCook/wing-headhunter). It adds multicast flow support for Dante devices using ARC protocol 2.8.12 and a PTPv2 clock setting. Please report problems with these additions here rather than to Chris.

NetAudio discovers, routes, configures and monitors Dante network audio devices without Dante Controller. It provides a command-line interface, a web interface served by a background daemon, an HTTP API with live events, and a Rust protocol library.

This particular fork is designed to be packaged with other software, and thus is not optimized for standalone use.

## What this fork adds

| Change | Where |
| --- | --- |
| Create, read back and delete native multicast transmit flows on devices using ARC protocol 2.8.12 (0x280C) | CLI and web UI |
| Switch a device's PTPv2 multicast clock port on or off without enabling AES67 mode | CLI (`device config ptpv2`) and web UI (Clocking panel) |
| Ask newly found devices for their encoding when it is not otherwise known, so flow plans no longer report an unknown audio format | Daemon |
| Keep clock status fresh while the Clocking panel is open, for devices that only report it when asked | Web UI |
| Offer AES67 configuration on devices that list the AES67 setting but do not report their capabilities, and read their lock state so settings can be changed | Daemon |
| Let CLI status readbacks (clock, sample rate, encoding, lock) work while the daemon is running | CLI |
| Choose the address the HTTP API listens on (`--listen`), for example loopback only | Daemon |
| Advertise the daemon over mDNS as `netaudio-<hostname>.local`, so it never collides with the machine's own `<hostname>.local` | Daemon |
| Change Dante redundancy (Switched, Redundant, Separated) on devices that offer it as a list of modes | CLI and web UI |
| Switch PTPv2 delay requests between multicast and unicast | Web UI and API |
| Flow performance table: latency, frames per packet and channels per unicast flow, for sent and received flows ([documentation](docs/flow-performance.md)) | Web UI |
| Rebuild a device's flows in one step, so unicast flows pick up new flow performance settings (Config → Flow performance → Rebuild flows) | Web UI |
| Credits at the bottom of every page | Web UI |
| Create several multicast flows at once (`flow create-batch`, Channels per flow) | CLI and web UI |
| Patch one device to another 1:1 in one step, for the number of channels you choose (Routing → Patch 1:1) | Web UI |
| Remove the native audio and video endpoint, the JACK and PulseAudio host workers, the daemon's host audio feature, and NumPy, JACK-Client and pulsectl-asyncio | Packaging |
| Remove the MCP server, its OAuth sign-in and the `daemon mcp-*` commands | Daemon and CLI |
| API version 2: every request must send `NetAudio-API-Version: 2` (or `api_version=2` in the query), so clients written for upstream's API 1 are refused | API |
| Name devices by MAC address in any request, including a subscription's transmitter, so requests keep working after a rename | API |
| Serve the API, web UI and event stream on a Unix socket, and record the client's Unix user with each operation in the event journal. The CLI uses the socket when it finds one. | Daemon and CLI |
| Turn the TCP port off (`tcp = false`), for a daemon that only listens on its socket | Daemon |
| Stop advertising the daemon over mDNS, so netaudio sends only Dante traffic on the Dante interface | Daemon |
| After a device is renamed, keep one record for it: remove the record under its previous name | Daemon |
| Stop browsing mDNS channel and video services in the daemon. A standing browser re-queried every channel of every device every 96 s, which caused latency spikes on slow links. | Daemon |
| Stop resolving mDNS channel and video services in the CLI, and drop the `media_service` field from transmit channels | CLI |
| Choose the Dante interface in the config file, or change it while the daemon runs in Settings, with `netaudio daemon interface` or with `PUT /dante-interface` | Daemon, CLI, API and web UI |
| Start without an address on the Dante interface, and restart the daemon's services when the address changes | Daemon |
| Keep files in systemd's state and configuration directories when the daemon runs as a system service | Daemon |
| Add the `brcook-netaudio.service` system unit, and control it with `netaudio daemon start`, `stop`, `restart` and `status` | Packaging and CLI |
| Leave the web UI files out of the wheel; the daemon contains them | Packaging |
| Drop `cryptography`: the daemon creates its own TLS certificate, and `netaudio daemon tls` no longer lists a named certificate's names and expiry date | CLI |
| Keep the event journal within 100,000 events or 1 GB (`event_journal_retention`, `event_journal_maximum_megabytes`) | Daemon |
| Turn writing signal level history to disk on or off, off by default (Settings → Signal history; `level_history` sets the default) | Web UI and daemon |
| Remove the iOS and iPadOS app packaging | Repository |
| Build faster for testing with `NETAUDIO_BUILD_PROFILE=quick` | Packaging |
| Add the `brcook-netaudio` Debian package for Debian 13 (amd64 and arm64), attached to each release with `SHA256SUMS` | Packaging |
| Check GitHub once a day for a newer release (`GET /updates`), and install it with `netaudio upgrade` | Daemon, CLI and API |

The flow changes apply only to devices advertising protocol 0x280C, and the PTPv2 setting is only offered where the device's clock status reports support for it. Other devices behave as they do upstream.

## Installation

This fork is installed as part of Virgil and Headhunter and is not published to PyPI. Its releases are numbered independently of upstream, starting at 1.0.0, and each one attaches Linux wheels (x86-64 and ARM, manylinux_2_28) to its [GitHub release](https://github.com/BRCook/netaudio/releases).

> [!WARNING]
> `uv tool install netaudio`, `pip install netaudio`, the AUR package and the `s00pcan/netaudio` container all install the **original** netaudio, not this one!

To build from a clone, you need Rust 1.89 or later and uv:

```bash
uv tool install ".[redis]"
```

Release builds take several minutes, which keeps the daemon small. For testing, `NETAUDIO_BUILD_PROFILE=quick` builds faster, and the daemon is larger and slower.

### Debian package

Each release also attaches `brcook-netaudio_<version>_amd64.deb` and `_arm64.deb`, for Debian 13. The package runs netaudio as the shared system service, `brcook-netaudio`, which Virgil, Headhunter and other programs reach through `/run/brcook-netaudio/api.sock`. It installs:

| Path | Contents |
|---|---|
| `/opt/brcook-netaudio` | netaudio's wheels, and the venv built from them when installing |
| `/opt/brcook-netaudio/bin/netaudio-daemon` | The daemon the service runs |
| `/usr/bin/brcook-netaudio` | The CLI. `/usr/bin/netaudio` is left free for upstream netaudio. |
| `/usr/lib/systemd/system/brcook-netaudio.service` | The unit |
| `/etc/brcook-netaudio/config.toml` | The settings |

Installing creates the `brcook-netaudio` user and group, then enables and starts the service. The service receives meters on port 8762, and a netaudio bundled with another program keeps 8752. To use the socket, join the group:

```bash
sudo apt install ./brcook-netaudio_<version>_amd64.deb
sudo usermod -a -G brcook-netaudio $USER
```

Removing the package keeps `/etc/brcook-netaudio` and the history in `/var/lib/brcook-netaudio`. Purging removes them and the user. The group stays while other users are in it, and installing again reuses it.

The package declares `Provides: netaudio-api-2`. A program that needs version 2 of the API depends on that.

To build the package, run `packaging/build.sh <version> <wheel> [output folder]` as root on Debian 13, on the architecture being built.

The release workflow builds the wheels and both packages when a version is tagged. To build them from a branch without releasing anything, run the workflow by hand (Actions, "release", "Run workflow") on that branch. The files are kept with the run, as `brcook-netaudio-wheel-*` and `brcook-netaudio-deb-*` downloads.

GitHub signs a statement that each released file was built by the release workflow. To check a download:

```bash
gh attestation verify brcook-netaudio_<version>_amd64.deb --repo BRCook/netaudio
```

#### Upgrading

The daemon asks GitHub for netaudio's latest release a minute after starting, then once a day. The web UI's Settings, `netaudio daemon status` and `GET /updates` say when a newer one is available. To install it:

```bash
sudo brcook-netaudio upgrade          # asks before installing
brcook-netaudio upgrade --check       # only says whether there's a newer release
```

`upgrade` downloads the package for this machine's architecture and `SHA256SUMS` from the GitHub release, checks the package against it, and installs it with apt. The service restarts, and programs using it lose contact with Dante devices for a few seconds. Audio keeps playing.

To turn the daily check off, set `check_updates = false` under `[daemon]`, or `NETAUDIO_CHECK_UPDATES=false`.

## Quick start

Start the daemon and open the web interface:

```bash
netaudio daemon start
netaudio daemon web --open
```

Use `netaudio --help` for the command list and `netaudio COMMAND --help` for individual commands.

Select devices with filters placed before the command: `-n` matches names (including quoted patterns such as `'stage-*'`), `-s` matches server names, `-m` matches MAC addresses, and `--host` selects an IP address. Add `--json` for structured output:

```bash
netaudio -n console device show
netaudio --json -n console device show
```

Commands that change a device send the change and return. Add `--verify` before the command to wait until a fresh readback confirms it.

### Channels and routing

Channels use `tx:NUMBER` or `rx:NUMBER`; a channel name can replace the number. For example, rename input 1 of `stagebox` and connect output 1 of `console` to it:

```bash
netaudio -n stagebox channel name rx:1 vocal-in
netaudio subscription add --tx tx:1@console --rx rx:1@stagebox
netaudio subscription remove --rx rx:1@stagebox
```

### Multicast flows

Describe the flow in a JSON file. Devices using ARC 2.8.12 identify flows by a media-local identifier, which Dante Controller numbers downward from 32:

```json
{
  "schema_version": 1,
  "media_mode": "native_dante",
  "flow_type": "multicast",
  "identity": { "media_local_flow_id": 32 },
  "channel_slots": [
    { "slot": 1, "transmitter_channel": 1 },
    { "slot": 2, "transmitter_channel": 2 }
  ]
}
```

Check the plan, which sends nothing to the device, then create, list and delete the flow:

```bash
netaudio -n console flow plan flow.json
netaudio -n console flow apply flow.json --yes
netaudio -n console flow inspect
netaudio -n console flow delete --slot 32 --yes
```

The web interface offers the same in the device's transmit flows section, where the new-flow form asks for a media-local flow identifier on these devices.

To create several flows at once, `flow create-batch` splits a channel range into flows of a given size. This creates five flows on `console` (channels 1–14, 15–28, 29–42, 43–56 and 57–64), numbered downwards from 32 as Dante Controller does:

```bash
netaudio -n console flow create-batch --channels 1-64 --per-flow 14 --yes
```

Add `--print` to see the flow specifications without creating anything. Flows are created one at a time and checked by readback; the command stops at the first flow that isn't confirmed.

In the web interface, fill in **Channels per flow** on the new-flow form to do the same: the flow identifier becomes the first of the batch, and **Plan** checks every flow before **Create** makes them in turn.

### PTPv2 without AES67

```bash
netaudio -n console device config ptpv2
netaudio -n console device config ptpv2 on
netaudio -n console device config ptpv2 off
```

Each change is confirmed by reading the clock status back. In the web interface, use **PTPv2 multicast** in the device's Clocking panel.

> [!IMPORTANT]
> Some devices do not keep this setting when their Dante interface restarts. Switch it on again after a reboot.

### Presets

Save selected devices, then preview the saved settings before applying them:

```bash
netaudio -n 'stage-*' preset save stage
netaudio preset show stage
netaudio preset load stage
```

`preset show` reads current device state but makes no changes. Presets are XML files in `presets/` beside the configuration file; use `preset list` to see them, or supply an explicit `.xml` path. Saving over an existing file requires `--force`.

## Configuration

`netaudio config path` shows which configuration file is used. Restart the daemon after changing it.

The daemon serves HTTPS on port 4781 with a self-signed certificate that it creates and renews automatically. Plain HTTP on port 4780 stays available on loopback for the local CLI and browser; `netaudio daemon web` lists the addresses. To use your own certificate or other ports:

```toml
[daemon]
tls_certificate = "/path/to/certificate.pem"
tls_key = "/path/to/private-key.pem"
tls_port = 4781
port = 4780
```

To serve plain HTTP on the network instead, set `no_ssl = true` under `[daemon]`.

To keep the API off the network, bind the plain HTTP listener to loopback with `listen = "127.0.0.1"` under `[daemon]`, `netaudio daemon run --listen 127.0.0.1`, or `NETAUDIO_LISTEN=127.0.0.1`. Discovery and device control still use the Dante network as usual, and the local CLI and browser keep working over loopback. An HTTPS listener, if TLS is enabled, still faces the network, so combine this with `no_ssl = true` for a loopback-only daemon.

On Linux, the daemon also listens on a Unix socket, `brcook-netaudio/api.sock` under `XDG_RUNTIME_DIR`, with mode 0660. As a system service with `RuntimeDirectory=brcook-netaudio`, it uses `/run/brcook-netaudio/api.sock`. The CLI tries the system service's socket first, then your own, then port 4780. To choose another path, or turn the socket off:

```toml
[daemon]
socket = "/path/to/api.sock"  # or false for no socket
tcp = false                   # listen on the socket only
```

`--socket` and `NETAUDIO_SOCKET` set the path for both the CLI and the daemon. `NETAUDIO_TCP=false` turns the TCP port off. With `tcp = false`, the daemon doesn't serve HTTP or HTTPS on the network.

### Dante interface

By default, the daemon looks for Dante devices on every interface. To use one interface, set it under `[daemon]`, or change it while the daemon runs, in the web UI's Settings or with the CLI:

```toml
[daemon]
interface = "enp1s0.20"
```

```bash
netaudio daemon interface            # show the interface and the ones available
netaudio daemon interface enp1s0.20  # use enp1s0.20
netaudio daemon interface --clear    # go back to the config file's interface
```

A change restarts the daemon's services in the same process, which takes a few seconds. The API offers the same at `GET` and `PUT /dante-interface`. `--interface` and `NETAUDIO_INTERFACE` override both, and the daemon then refuses changes through the API.

If the interface has no IPv4 address, the daemon starts anyway and waits for one. Until then, it answers `/server-info`, `/dante-interface`, `/updates` and `/shutdown`, and returns HTTP 503 for everything else. When the interface's address changes, the daemon's services restart on the new address.

For a Dante Domain Manager network, `netaudio ddm login --default` guides you through connecting to a server and choosing a domain.

### Files

| Files | Daemon you start yourself | System service |
|---|---|---|
| `config.toml` | `~/.netaudio`, `$XDG_CONFIG_HOME/netaudio` or `~/.config/netaudio`, whichever has one first, or `NETAUDIO_CONFIG` | `$CONFIGURATION_DIRECTORY`, such as `/etc/brcook-netaudio` |
| `preferences.json`, `presets/`, `web-assets/`, `tls/daemon.pem` | Next to `config.toml` | `$STATE_DIRECTORY`, such as `/var/lib/brcook-netaudio` |
| `event_journal.sqlite`, `level_history.sqlite`, `shure_devices.json`, `packet_capture.sqlite` | `~/.local/share/netaudio` | `$STATE_DIRECTORY` |
| `api.sock` | `$XDG_RUNTIME_DIR/brcook-netaudio` | `$RUNTIME_DIRECTORY`, such as `/run/brcook-netaudio` |

`systemd/brcook-netaudio.service` is the unit for the system service. It runs the daemon as user `brcook-netaudio`, with the TCP port off and meters on port 8762. With it installed, `netaudio daemon start`, `stop`, `restart` and `status` control the system service.

systemd sets `CONFIGURATION_DIRECTORY`, `STATE_DIRECTORY` and `RUNTIME_DIRECTORY` from the unit's `ConfigurationDirectory=`, `StateDirectory=` and `RuntimeDirectory=`. Paths set in `config.toml` take precedence.

To move a daemon's history into the system service, stop both, then copy the files from the old home's `.local/share/netaudio`, and `preferences.json` and `presets/` from next to its `config.toml`, into the state directory. Give them to the service's user.

### Firewall

Allow these UDP ports from the Dante network: 4440, 4444, 4455, 5353, 8700–8708, 8751 and 8800. Also allow the HTTPS port (4781 by default) from any computer that opens the web interface.

## Troubleshooting

Use `netaudio daemon status` to check the daemon and `netaudio daemon logs -f` to follow its logs. Logs default to warnings and errors. For detailed logging, stop the background daemon and run it in the foreground:

```bash
netaudio daemon stop
netaudio --log-level DEBUG daemon run
```

The browser's Events page keeps recent events and issues in memory, and restarting the daemon clears them. Save them first with `netaudio events export --file events.json`.

The event journal on disk keeps the newest 100,000 events, and deletes older ones sooner if the events take up more than 1 GB, so it no longer grows without limit. Set `event_journal_retention` (events) and `event_journal_maximum_megabytes` under `[daemon]` to change either limit.

## Background

NetAudio is an independent interoperability project and is not affiliated with or endorsed by Audinate. It grew out of packet capture replay and modification experiments first written up in a [Gearspace discussion](https://gearspace.com/board/music-computers/1221989-dante-routing-without-dante-controller-possible.html). The original project is by Chris Ritsen. This fork's additions were developed and tested against Dante devices using ARC 2.8.12 (0x280C), with Dante firmware 4.2.9.4.

The original NetAudio is released into the public domain under the Unlicense ([LICENSE-UPSTREAM](LICENSE-UPSTREAM)). This fork, like Virgil and Headhunter, is released under the GNU Affero General Public License version 3 or later; see [LICENSE](LICENSE).