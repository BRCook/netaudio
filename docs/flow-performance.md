# Flow performance

Dante sends audio in packets. Flow performance settings decide how much audio goes into each one, and how long a receiver waits before it plays that audio out.

Small packets give you low latency. They also mean a *lot* of packets, and every packet carries 55 bytes of headers whether it holds 2 channels or 20. Switches cope with that. Wireless links, firewalls and busy uplinks often don't.

> [!CAUTION]
> These settings can silence a flow or fill it with clicks. netaudio comes with no warranty; see sections 15 and 16 of the [licence](../LICENSE).

## The settings

| Setting | Raising it | Lowering it |
|---|---|---|
| **Frames per packet** | Fewer, bigger packets. More delay before each packet leaves. | More, smaller packets. Less delay. |
| **Channels per unicast flow** | Fewer flows with bigger packets. | More flows with smaller packets. |
| **Receive latency** | More room for packets that arrive late. More delay you hear. | Less delay you hear. Late packets when the network can't keep up. |

A frame is one sample of every channel in the flow. At 48 kHz, 16 frames per packet is 0.33 ms of audio.

You'll find these on a device's **Config** page under **Flow performance**. Each field shows the device's current value underneath, along with the range the device accepts where it reports one.

| Row | Applies to | Settings |
|---|---|---|
| **Multicast, sent** | Multicast flows the device sends | Latency, frames per packet |
| **Unicast, sent** | Unicast flows the device sends | Latency, frames per packet |
| **Receive** | Flows the device receives | Latency, frames per packet, channels per unicast flow |

**Apply** writes that row to the device and reads it back. You'll see **Verified** when the device stored what you entered, or **Contradicted** when it stored something else. Devices can refuse values inside the range they report, and some keep their multicast latency at or above their unicast latency.

Each row changes only its own settings.

## Who decides what

| Setting | Set on | What it does |
|---|---|---|
| Multicast latency | Sender | Sent with each multicast flow |
| Multicast frames per packet | Sender | Packet size of the multicast flows it sends |
| Unicast latency | Sender | The lowest latency a receiver can use for this sender's unicast flows |
| Unicast frames per packet | Sender | The fewest frames per packet a receiver can use for this sender's unicast flows |
| Receive latency | Receiver | How long the receiver waits before playing audio out |
| Receive frames per packet | Receiver | Frames per packet of the unicast flows it receives |
| Channels per unicast flow | Receiver | How many channels each unicast flow carries |

A **multicast flow** belongs to the sender. Its channels are fixed when the flow is created.

A **unicast flow** is set up by the receiver when it subscribes. The receiver's settings decide the flow, and the sender's unicast settings are minimums:

- **Latency**: the receiver's receive latency or the sender's unicast latency, whichever is higher.
- **Frames per packet**: the receiver's receive value rounded down to a power of two, or the sender's unicast value if that's higher.
- **Channels**: the receiver's channels per unicast flow. Dante devices start at 4.

| Sender's unicast frames per packet | Receiver's receive frames per packet | Packets carry |
|---|---|---|
| 8 | 16 | 16 frames |
| 8 | 12 | 8 frames |
| 8 | 24 | 16 frames |
| 16 | 8 | 16 frames |
| 4 | 6 | 4 frames |

If you want low settings on a receiver, keep the sender's unicast latency and frames per packet at or below them.

A receiver always uses a matching multicast flow when one exists. To move channels to unicast, delete the multicast flows on the sender.

## Stuff each packet

64 channels each way at 48 kHz, 24-bit. That's 73.7 Mbit/s of audio before headers:

| Channels per flow | Frames per packet | Flows | Packets per second | Packetization delay | Mbit/s | Spent on headers |
|---|---|---|---|---|---|---|
| 4 | 4 | 16 | 192,000 | 0.08 ms | 158.2 | 84.5 Mbit/s |
| 4 | 32 | 16 | 24,000 | 0.67 ms | 84.3 | 10.6 Mbit/s |
| 8 | 32 | 8 | 12,000 | 0.67 ms | 79.0 | 5.3 Mbit/s |
| 16 | 16 | 4 | 12,000 | 0.33 ms | 79.0 | 5.3 Mbit/s |
| 16 | 8 | 4 | 24,000 | 0.17 ms | 84.3 | 10.6 Mbit/s |

The first row sends more header than audio.

More channels per flow lets you use fewer frames per packet at the same packet rate. 16 × 16 sends exactly as many packets as 8 × 32, at half the delay.

**Divide your channels evenly.** A unicast flow carries every channel in every packet, used or not. 64 channels at 14 per flow need five flows, and the fifth carries 6 empty channels: another 6.9 Mbit/s of nothing.

**Check what the sender can handle.** Senders limit how many channels a unicast flow can carry.

## Don't overstuff them

A packet holds up to 1,463 bytes of audio: a 1,500-byte MTU, less 20 bytes of IP header, 8 of UDP and 9 of Dante header. A unicast flow that needs more doesn't fail loudly. It stays silent, and the sender sends empty packets in its place. 16 channels at 32 frames per packet needs 1,536 bytes. That flow will never make a sound.

Some links have a smaller MTU than 1,500 bytes. Check yours.

Big packets also cost more when one goes missing. A lost packet takes every channel in the flow with it, for as many frames as the packet held.

We suggest 700 to 1,400 bytes of audio per packet.

## Set the latency last

Frames per packet is the first part of your latency. The rest is the time packets spend crossing the network, plus how much that time varies. The receive latency has to cover all of it, with a margin for the worst moments.

Pick your frames per packet and channels first. Then rebuild the flows, watch the highest latency the receiver reports, and set the receive latency comfortably above it. A wireless link needs more margin than a cable.

## Stats

Under the table, **Stats** shows what the values you've typed mean for each flow before you apply them:

| Column | Calculation |
|---|---|
| Packetization delay | frames per packet ÷ sample rate |
| Packets per second, per flow | sample rate ÷ frames per packet |
| Packet size, per flow | channels × bytes per sample × frames per packet + 37 bytes of headers |
| Mbit/s per flow | (packet size + 18) × packets per second × 8 |

Packet sizes over 1,400 bytes show in red, with a note when they won't fit in a 1,500-byte MTU.

You'll see a line for each kind of flow netaudio can calculate:

- **Receive**: the row's channels per unicast flow, at its frames per packet rounded down to a power of two. When those differ, the **Frames per packet** column shows both, like "24 → 16". A sender with a higher unicast frames per packet raises it further.
- **Multicast, sent**: one line for each channel count among the device's multicast flows.

Unicast packet size is chosen by the receiver. Look for those stats on the receiving device.

## When changes take effect

- **Unicast flows** keep the settings they were created with. **Rebuild flows**, at the top of the table, removes and remakes every subscription to and from the device, so its unicast flows use the current settings. Audio on those channels stops for a moment.
- **Multicast flows** pick up a new frames per packet on some devices. Those devices remove any multicast flow that no longer fits in a packet, and its receivers move to unicast.
- **Device latency** only appears on the **Config** page for devices without this table. It sets the unicast and receive latency together.

## A starting point

1. Set the sender's unicast latency and frames per packet at or below what you plan to use.
2. On the receiver, pick channels per unicast flow that divide your channel count evenly. 16 works well for 64 channels.
3. Pick frames per packet for 700 to 1,400 bytes of audio per packet, using a power of two: 4, 8, 16 or 32. **Stats** shows the result as you type.
4. Set the receive latency high for now. 3 ms is a safe start for a wireless link.
5. Select **Rebuild flows**.
6. Watch the receiver's flows, highest latency and late packets. Lower the receive latency once you know where the network sits.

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

   You should see four unicast flows of 16 channels.

## Device properties

| Setting | Property |
|---|---|
| Multicast latency, frames per packet | `0x8204`, `0x0210` |
| Multicast frames-per-packet range | `0x0213` (minimum), `0x0212` (maximum) |
| Unicast latency, frames per packet | `0x8205`, `0x0211` |
| Receive latency, frames per packet | `0x8301`, `0x0310` |
| Receive frames-per-packet range | `0x0311` (minimum), `0x0312` (maximum) |
| Channels per unicast flow | `0x0303` |
