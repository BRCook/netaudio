# Flow performance

Flow performance settings control how a Dante device packs audio into network packets:

- **Latency**: how long a receiver waits before playing audio out.
- **Frames per packet**: how many samples of each channel go into one packet.
- **Channels per unicast flow**: how many channels share one unicast flow.

Together they set the latency you hear, the size of each packet and the number of packets per second on the network. Fewer, larger packets are easier on switches and wireless links. Fewer frames per packet give lower latency.

You'll find the settings on a device's **Config** page under **Flow performance**. Each row shows the device's current values under the fields, along with the range the device accepts where it reports one.

## The table

| Row | Applies to | Settings |
|---|---|---|
| **Multicast, sent** | Multicast flows the device sends | Latency, frames per packet |
| **Unicast, sent** | Unicast flows the device sends | Latency, frames per packet |
| **Received** | Flows the device receives | Latency, frames per packet, channels per unicast flow |

**Apply** writes the row's values to the device and reads them back. The result is **Verified** when the device stored what you entered, and **Contradicted** when it stored something else. A device can refuse a value inside the range it reports; some devices keep their multicast latency at or above their unicast latency.

Each row changes only the settings in that row.

## Which device decides what

| Setting | Set on | Effect |
|---|---|---|
| Multicast latency | Sender | Sent with each multicast flow |
| Multicast frames per packet | Sender | Packet size of the multicast flows it sends |
| Unicast latency | Sender | The lowest latency a receiver can use for this sender's unicast flows |
| Unicast frames per packet | Sender | The fewest frames per packet a receiver can use for this sender's unicast flows |
| Received latency | Receiver | How long the receiver waits before playing audio out |
| Received frames per packet | Receiver | Frames per packet of the unicast flows it receives |
| Channels per unicast flow | Receiver | How many channels each unicast flow carries |

A **multicast flow** belongs to the device that sends it. Its channels are set when the flow is created.

A **unicast flow** is set up by the receiver when it subscribes to channels on another device. The receiver's settings decide the flow, and the sender's unicast settings act as minimums:

- **Latency**: the higher of the receiver's received latency and the sender's unicast latency.
- **Frames per packet**: the receiver's received value rounded down to a power of two, or the sender's unicast value if that's higher.
- **Channels**: the receiver's channels per unicast flow. Dante devices use 4 by default.

| Sender's unicast frames per packet | Receiver's received frames per packet | Packets carry |
|---|---|---|
| 8 | 16 | 16 frames |
| 8 | 12 | 8 frames |
| 8 | 24 | 16 frames |
| 16 | 8 | 16 frames |
| 4 | 6 | 4 frames |

Each unicast flow carries all its channels in every packet, including unused ones. With 24 channels per flow, 64 channels need three flows of 24, and the third carries 8 empty channels.

A unicast flow whose packets would be larger than the MTU stays silent: the sender sends empty packets in place of audio. For example, 16 channels at 32 frames per packet needs 1,536 bytes of audio, more than a 1,500-byte packet holds.

A receiver always uses a matching multicast flow when one exists. To move channels from multicast to unicast, delete the multicast flows on the sender.

### Channels per unicast flow

Senders limit how many channels a unicast flow can carry. One tested sender, at 16 frames per packet:

| Channels per flow | Result |
|---|---|
| 16 or 20 | Clean audio |
| 24 | Audio with a constant high-pitched crackle |
| 32 or 64 | No audio |

For 64 channels, 16 channels per flow fills every flow.

## Stats

Under the table, **Stats** shows what the frames per packet you've entered mean for each flow, before you apply them:

| Column | Calculation |
|---|---|
| Packetization delay | frames per packet ÷ sample rate |
| Packets per second, per flow | sample rate ÷ frames per packet |
| Packet size, per flow | channels × bytes per sample × frames per packet + 37 bytes of headers |
| Mbit/s per flow | (packet size + 18) × packets per second × 8 |

Packet sizes over 1,400 bytes show in red, with a note when they exceed the 1,500-byte MTU.

The table has a line for each kind of flow it can calculate:

- **Received**: the row's channels per unicast flow, and its frames per packet rounded down to a power of two. When the two differ, the **Frames per packet** column shows both, for example "24 → 16". A sender with a higher unicast frames per packet raises the value further.
- **Multicast, sent**: one line for each channel count among the device's multicast flows.

The packet size of unicast flows is chosen by the receiver; their stats appear on the receiving device.

## When changes take effect

- **Unicast flows** keep the settings they were created with. Remove the subscriptions and add them again to rebuild the flows with new values.
- **Multicast flows** pick up a new frames-per-packet value on some devices. Those devices remove any multicast flow whose packets would no longer fit, and its receivers move to unicast.
- **Device latency** appears on the **Config** page only for devices without this table. It sets the unicast and received latency together.

## Packet size and packet rate

For a flow of `channels` channels at `bytes` bytes per sample (2 for 16-bit, 3 for 24-bit, 4 for 32-bit):

- Audio per packet = channels × bytes × frames per packet
- Packets per second = sample rate ÷ frames per packet
- Packing delay = frames per packet ÷ sample rate

Each packet carries a 9-byte Dante audio header, an 8-byte UDP header and a 20-byte IP header. With the standard 1,500-byte MTU, a packet holds up to 1,463 bytes of audio. Devices refuse or remove flows that don't fit.

On the wire, each packet adds an 18-byte Ethernet header and checksum. A flow of 16 channels at 16 frames per packet sends 805-byte packets, 823 bytes on the wire, 3,000 times a second: 19.8 Mbit/s.

Packing delay is the first part of the latency. The rest is the time packets spend crossing the network, plus variation in that time. The receiver's latency setting has to cover all of it, with a margin for the worst moments.

### Examples

64 channels each way at 48 kHz, 24-bit:

| Channels per flow | Frames per packet | Audio per packet | Flows | Packets per second | Packing delay |
|---|---|---|---|---|---|
| 4 | 4 | 48 B | 16 | 192,000 | 0.08 ms |
| 4 | 32 | 384 B | 16 | 24,000 | 0.67 ms |
| 8 | 32 | 768 B | 8 | 12,000 | 0.67 ms |
| 16 | 16 | 768 B | 4 | 12,000 | 0.33 ms |
| 14 | 32 | 1,344 B | 5 | 7,500 | 0.67 ms |

For a given packet size, more channels per flow with fewer frames per packet keeps the packet rate the same and lowers the latency. The 16 × 16 row sends the same 12,000 packets per second as 8 × 32, at half the packing delay.

## Choosing values

1. Pick the frames per packet from the latency you need. Packing delay should be a small part of the receive latency. For unicast flows, use a power of two: 4, 8, 16 or 32.
2. Fill packets: choose channels per flow that put 700 to 1,400 bytes of audio in each packet. The **Stats** table shows the result as you type.
3. Set the receive latency above the highest latency the receivers report, with a margin. A wireless link needs more margin than a cable.
4. Rebuild the subscriptions, then check the receiver's flows and late packets.

## Command line

The same settings are available from the command line. Latency is in microseconds.

```bash
netaudio -n DEVICE device config transmit-flow-performance LATENCY FRAMES
netaudio -n DEVICE device config unicast-performance LATENCY FRAMES
netaudio -n DEVICE device config receive-flow-performance LATENCY FRAMES
netaudio -n DEVICE device config receive-flow-default-slots CHANNELS
```

### Example: 16 channels at 16 frames per packet

To send 64 channels from `ConsoleA` to `ConsoleB` as four unicast flows at 3 ms:

1. Set the receiver's latency and frames per packet:

   ```bash
   netaudio -n ConsoleB device config receive-flow-performance 3000 16
   ```

2. Set the receiver's channels per unicast flow:

   ```bash
   netaudio -n ConsoleB device config receive-flow-default-slots 16
   ```

3. Rebuild the subscriptions:

   ```bash
   netaudio -n ConsoleB subscription remove --all
   netaudio subscription add --tx ConsoleA --rx ConsoleB
   ```

4. Check the flows:

   ```bash
   netaudio -n ConsoleB flow receiver-list
   ```

   The list shows four unicast flows of 16 channels.

## Device properties

| Setting | Property |
|---|---|
| Multicast latency, frames per packet | `0x8204`, `0x0210` |
| Multicast frames-per-packet range | `0x0213` (minimum), `0x0212` (maximum) |
| Unicast latency, frames per packet | `0x8205`, `0x0211` |
| Received latency, frames per packet | `0x8301`, `0x0310` |
| Received frames-per-packet range | `0x0311` (minimum), `0x0312` (maximum) |
| Channels per unicast flow | `0x0303` |
