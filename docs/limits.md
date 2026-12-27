# Limits

This page lists what margay leaves out, within each section by how much we expect it to change a result. The page of each [reproduction](../reproductions/README.md) lists what is missing from that protocol.

## Hosts

- Host latency is constant and part of the delay of the link to the host. CPU, PCIe and NIC queues that grow with load are not modeled.
- No real application, operating system or driver runs in a simulation.
- An application cannot cancel a flow.
- Homa and the open-loop transport are done with a flow when its last packet leaves, so `HostNode::unfinished_flows` does not count a flow of theirs that lost packets.

## Switches

- Routes are shortest paths and do not change after a failure. Ultra Ethernet and MRC move away from a failed path at the host. A TCP flow that ECMP maps to a failed link stalls until the link returns, or with `protective_reroute` until an RTO moves it to a path that works.
- A switch cuts through only from links that are as fast as its fastest port. From a slower link it stores and forwards.
- Switch latency is the same for all packets of a switch.

## Links

- Link speeds do not change during a run.
- Random loss hits packets with equal probability, whatever their length. Bit errors hit long packets more often.
- A packet costs its bytes plus 8 of preamble and 12 of inter-frame gap. Forward error correction and the alignment of packets to 8 bytes are not modeled.

## Optical circuits

- The program `DemandAware` supports one circuit switch with one fiber per rack, and a circuit only carries traffic between its 2 racks.
- A class cannot be lossless (PFC or CBFC) in a network with a circuit switch.
- Hosts cannot attach to a circuit switch.
- A circuit switch passes a packet on at its last bit, so a cut-through switch behind it sees the packet 1 serialization delay late.
- A circuit joins 2 fibers of the same speed. Ports that agree on a lower speed when a circuit changes are not modeled. A schedule that joins 2 speeds is refused, and a circuit that a program sets up between them never locks.
- Link layer retry across a circuit recovers only what the sender's fiber loses.

## Transports

- Ultra Ethernet: RCCC has a constant credit rate, and CSIG measures available bandwidth but not delay or queue length.
- TCP: no handshake. The receive window is a constant. HyStart++ is not implemented. The RTO restarts when new data is acknowledged, as in RFC 6298. Linux also restarts it when it retransmits the first segment, and has fewer spurious RTOs where the RTT is more than half the minimum RTO.
- Repathing by TCP: PLB pauses for a fixed time after an RTO, where Linux adds a random one.
- MPTCP: a flow has all its subflows from the start, and each stays on its path. A segment is sent on another subflow only after an RTO, and nothing limits what waits for reassembly at the receiver.
- ExpressPass: credits have to return along the path of the data. With several paths that needs `Multipath::SourceRouting` in a Clos network whose switches are wired alike. Other networks are refused.
- pFabric: a queue tells flows apart by addresses and entropy value, so it is refused together with source routing, which uses up the entropy value on the way.

## Scale

- The largest network we have run has 8,192 hosts. The design target of 100,000 endpoints is not tested.
- Receivers remember completed flows so that they can answer late retransmissions. RoCEv2, TCP and MPTCP keep 34 to 41 bytes for each, the open-loop transport 93, and the others nothing.
- If switches share a buffer, use PFC or run a program that forwards, the lookahead is the delay of one link, and a run is slower and gains less from threads.
