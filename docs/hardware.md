# Hardware

margay's defaults for links and switches come from hardware that was in production or newly standardized at the end of 2026. This page gives each number, where it was read on 25 December 2026, and what the models do not capture. Every number is a field of a description, so a user with better data replaces it.

## Links

Ethernet has a standard at 1.6 Tb/s. The IEEE Standards Association approved IEEE Std 802.3dj-2026 on 9 December 2026. It adds 1.6 Tb/s and specifies 200, 400 and 800 Gb/s and 1.6 Tb/s on lanes of 200 Gb/s ([IEEE ComSoc technology blog](https://techblog.comsoc.org/2026/12/12/what-the-ieee-802-3dj-standard-and-1-6tbe-mean-for-high-speed-lans-and-infiniband/), [The Register](https://www.theregister.com/a/5316002)). The standard for 800 Gb/s on eight lanes of 100 Gb/s, IEEE 802.3df, dates from February 2024 ([xenospectrum](https://xenospectrum.com/en/ieee-ethernet-fiber-wiring/)).

`presets::ieee_802_3dj_2026::ethernet(gbps, reach)` gives a line at one of these speeds with Ethernet's 8 bytes before a frame and 12 idle bytes after. A byte takes a whole number of picoseconds at each: 10 ps at 800 Gb/s and 5 ps at 1.6 Tb/s.

The table shows how far a link reaches, by what carries it. The reach decides the delay, at about 5 ns a metre, which is what `model::cable(metres)` returns.

| Cable | Lanes of | Reach | Read from |
| --- | --- | --- | --- |
| Copper without electronics | 100 Gb/s | 2.5 m to 3 m | [Marvell](https://www.marvell.com/content/dam/marvell/en/public-collateral/dsp/marvell-800g-aec-product-brief.pdf), [NVIDIA](https://www.nvidia.com/en-zz/networking/interconnect/) |
| Copper without electronics | 200 Gb/s | under 0.7 m to slightly more than 1 m | [NVIDIA](https://www.nvidia.com/en-us/networking/ethernet/cable-accessories/), [Marvell](https://www.marvell.com/content/dam/marvell/en/public-collateral/dsp/marvell-1-6t-aec-product-brief.pdf) |
| Copper with electronics in the plugs | 100 Gb/s | up to 9 m | [Marvell](https://www.marvell.com/content/dam/marvell/en/public-collateral/dsp/marvell-800g-aec-product-brief.pdf) |
| Copper with electronics in the plugs | 200 Gb/s | 2.5 m to 6 m | [NVIDIA](https://www.nvidia.com/en-us/networking/ethernet/direct-attach-copper-cables/), [Marvell](https://www.marvell.com/content/dam/marvell/en/public-collateral/dsp/marvell-1-6t-aec-product-brief.pdf) |
| Multimode fibre | not said | 50 m to 100 m | [NVIDIA's guide](https://docs.nvidia.com/networking/display/cableovdev/dacs,+laccs,+aocs,+and+transceiver+interconnects) |
| Single-mode fibre | 200 Gb/s | 500 m or 2 km, by the optics | [NVIDIA](https://www.nvidia.com/en-us/networking/ethernet/direct-attach-copper-cables/) |

A rack is therefore wired in copper of a metre or two, 5 to 10 ns, and switches in different racks are joined by fibre of tens to hundreds of metres, 250 ns to a few microseconds.

## Switches

The table shows three switch chips of one maker, read from its pages.

| Chip | Capacity | Ports | What else |
| --- | --- | --- | --- |
| [Tomahawk 5](https://www.broadcom.com/products/ethernet-connectivity/switching/strataxgs/bcm78900-series) | 51.2 Tb/s | 64 of 800 Gb/s, 128 of 400, or 256 of 200 | one buffer shared by all ports |
| [Tomahawk 6](https://www.broadcom.com/company/news/product-releases/63146) | 102.4 Tb/s | 64 of 1.6 Tb/s, 128 of 800 Gb/s, 256 of 400, or 512 of 200 ([listing](https://www.mouser.in/new/broadcom/broadcom-bcm78910-tomahawk-6-switches)) | |
| [Tomahawk Ultra](https://www.broadcom.com/products/ethernet-connectivity/switching/strataxgs/bcm78920-series) | 51.2 Tb/s, also with frames of 64 bytes | 64 of 800 Gb/s, 128 of 400, or 256 of 200 | 250 ns of latency, link layer retry, credit-based flow control |

Broadcom gives 250 ns for the Tomahawk Ultra at full load and 600 to 1,000 ns as typical of switches in cloud computing ([its blog](https://www.broadcom.com/blog/tomahawk-ultra-ethernet-to-the-rescue-for-hpc-and-ai-scale-up), [its release](https://www.broadcom.com/company/news/product-releases/63341)). A [summary of its presentation](https://vimeo.com/1118828682) says the 250 ns run from the first bit in to the first bit out. `presets::tomahawk_ultra_bcm78920::INSIDE` is that number.

A switch in margay waits for the last bit of a frame unless told otherwise, and its time inside counts from there. `Network::cut_through(0)` makes that time count from the first bit, as the chip's figure does. A test sends one frame through such a switch and checks its arrival to the picosecond.

We did not find the size of a buffer on Broadcom's pages. A [third party's table](https://port-buffers.forwardingplane.net/concepts/broadcom-tomahawk5/) gives 165.2 MB for the Tomahawk 5 and 113.66 MB for the Tomahawk 4.

## What the models leave out

Ranked by how much we expect each to change a result.

1. A buffer shared between the ports of a switch. Each queue in margay has its own limit, and the chips above share one buffer.
2. Link layer retry and credit-based flow control, which the Tomahawk Ultra has and Ultra Ethernet 1.1 specifies. A full queue in margay drops or trims.
3. A switch that cuts through from a slow line to a faster one. The model would let a frame leave before its end has arrived, and nothing checks the speeds.
4. The time a host takes. A frame leaves a host the moment its transport sends it. The Homa paper's simulations add 1.5 µs of software at a host.
5. Forward error correction and the exact framing of a line. Every frame costs the same 8 and 12 bytes, though a real line aligns frames and lets the gap vary.
