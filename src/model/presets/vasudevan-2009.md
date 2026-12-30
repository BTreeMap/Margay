# vasudevan-2009

Vasudevan, Phanishayee, Shah, Krevat, Andersen, Ganger, Gibson and Mueller, "Safe and Effective Fine-grained TCP Retransmissions for Datacenter Communication", SIGCOMM 2009, <https://www.pdl.cmu.edu/ftp/Storage/sigcomm147-vasudevan.pdf>. Read on 2026-12-26 through a tool that answers questions about the page: Section 3.3, the simulation of Figure 2.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `SPEED` | 1 Gb/s | Section 3.3, every node |
| `BASE_RTT` | 100 µs | Section 3.3, under low load |
| `BUFFER_SIZE` | 33 kB | Section 3.3 has 32 kB for an output port. That is 21 packets in ns-2, which does not count the one on the wire |
| `BLOCK_SIZE` | 1 MB | Section 3.3, a fixed block over all servers |
| `JITTER` | 20 µs | Section 3.3, a random delay "of up to 20µs" |
| `tcp` | NewReno, 1,460 bytes a segment, a first window of 2, one connection for all blocks | margay's choice: the paper does not name the variant |
