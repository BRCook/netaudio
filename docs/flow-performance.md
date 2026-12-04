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

**Apply** writes the row's values to the device and reads them back. The result is **Verified** when the device stored what you entered, and **Contradicted** when it stored something else. A device can refuse a value inside the range it reports; the WING, for example, keeps its multicast latency at or above its unicast latency.

Each row changes only the settings in that row.

## Which device decides what

| Setting | Set on | Effect |
|---|---|---|
| Multicast latency | Sender | Sent with each multicast flow |
| Multicast frames per packet | Sender | Packet size of the multicast flows it sends |
| Unicast latency | Sender | The lowest latency a receiver can use for this sender's unicast flows |
| Unicast frames per packet | Sender | Packet size of the unicast flows it sends |
| Received latency | Receiver | How long the receiver waits before playing audio out |
| Received frames per packet | Receiver | A value the device stores for received flows; its effect isn't known |
| Channels per unicast flow | Receiver | How many channels each unicast flow carries |

A unicast flow uses the higher of the receiver's **Received** latency and the sender's **Unicast** latency. With the sender at 5 ms and the receiver at 3 ms, the flow runs at 5 ms, and the reverse also gives 5 ms.

A **multicast flow** belongs to the device that sends it. Its channels are set when the flow is created.

A **unicast flow** is set up by the receiver when it subscribes to channels on another device. The sender provides each flow with the channel count the receiver asks for. Dante devices ask for 4 by default.

The sender's unicast frames per packet setting is expected to set the packet size of its unicast flows. This follows from what the sender advertises to receivers and hasn't been confirmed on the wire.

A receiver always uses a matching multicast flow when one exists. To move channels from multicast to unicast, delete the multicast flows on the sender.

## When changes take effect

- **Unicast flows** keep the settings they were created with. Remove the subscriptions and add them again to rebuild the flows with new values.
- **Multicast flows** pick up a new frames-per-packet value on some devices, including the Behringer WING. The WING removes any multicast flow whose packets would no longer fit, and its receivers move to unicast.
- **Device latency** appears on the **Config** page only for devices without this table. It sets the unicast and received latency together.

## Packet size and packet rate

For a flow of `channels` channels at `bytes` bytes per sample (2 for 16-bit, 3 for 24-bit, 4 for 32-bit):

- Audio per packet = channels × bytes × frames per packet
- Packets per second = sample rate ÷ frames per packet
- Packing delay = frames per packet ÷ sample rate

The audio in each packet has to fit in a standard Ethernet frame: about 1,400 bytes once headers are added. Devices refuse or remove flows that don't fit.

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

1. Pick the frames per packet from the latency you need. Packing delay should be a small part of the receive latency.
2. Fill packets: choose channels per flow that put 700 to 1,400 bytes of audio in each packet.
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

1. Set the sender's unicast frames per packet:

   ```bash
   netaudio -n ConsoleA device config unicast-performance 3000 16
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
