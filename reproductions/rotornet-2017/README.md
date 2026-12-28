# RotorNet

[RotorNet](https://leed.sysnet.ucsd.edu/papers/RotorNet.pdf) (Mellette et al., SIGCOMM 2017) connects racks by rotor switches alone. These cycle through fixed matchings, whatever the traffic, so that each pair of racks has a circuit once per cycle. Uniform traffic fills all circuits over one hop. For other traffic the paper has RotorLB: a rack gives packets to racks that it currently has a circuit to, and those deliver them with their own next circuit. In margay RotorLB carries between 90% and 100% of the most that two hops can, from one pair of racks up to uniform traffic.

## Setup

As in Figure 8a of the paper there are 16 racks and 4 rotor switches with 4 matchings each. A slot takes 200 µs, of which 20 are dark, and links run at 100 Gb/s. A rack has 4 hosts, one per rotor switch. margay is `examples/rotornet_2017.rs` with the preset [`rotornet-2017`](../../src/model/presets/rotornet-2017.md), and RotorLB runs in the hosts. Before the quota of a slot is shared, hosts offer what they have for other racks and the receivers accept what they can deliver.

Some pairs of racks, chosen at random, have an unlimited backlog. We measure how much arrives in the second half of 20 cycles, as a share of the speed of all hosts. No packet leaves in the last 3 µs of a slot, so at most 88.5% can arrive.

The paper compares RotorLB with an ideal from a linear program, and so do we. [ideal.py](ideal.py) computes the most that direct circuits and two hops can carry for the same pairs of racks.

## Results

The table shows throughput by the number of pairs of racks with traffic, of 240 in total.

| Pairs of racks | One hop, computed | margay | Two hops, linear program | RotorLB in margay | of the ideal |
| --- | --- | --- | --- | --- | --- |
| 1 | 0.35% | 0.35% | 5.19% | 5.02% | 97% |
| 16 | 5.53% | 5.51% | 36.30% | 34.03% | 94% |
| 16, a permutation | 5.53% | 5.51% | 44.25% | 43.16% | 98% |
| 48 | 16.59% | 16.51% | 49.78% | 45.61% | 92% |
| 96 | 33.19% | 33.07% | 58.08% | 52.78% | 91% |
| 144 | 49.78% | 49.59% | 66.37% | 60.05% | 90% |
| 192 | 66.38% | 66.14% | 74.67% | 69.41% | 93% |
| 240, uniform | 82.97% | 82.69% | 82.97% | 82.69% | 100% |

The paper gives these curves without numbers. What it says about them holds:

- One pair of racks gets as many times its one-hop throughput as there are other racks. On the 8 racks of the paper's prototype that is 7 times, and 6.8 times in margay (`racks=8 rotors=2`).
- With uniform traffic RotorLB sends everything over one hop.
- A permutation is the worst case, because most packets cross the network twice. Of the 88.5% it gets 49% with 16 racks and 48% with 64. The paper has 50%.

## Differences

- Between one pair and uniform traffic RotorLB misses 2% to 10% of the ideal. The linear program knows all traffic and maximizes the total. RotorLB sees one slot at a time and shares it evenly among the pairs.
- The racks of the paper's simulator exchange offers as a whole. In margay each host does, and the receivers divide what is left.
- Not run: the 256 racks of Figure 8b, and the traffic mixes and Fat Trees that the paper compares with.

[Opera](../opera-2020/README.md#a-shuffle-by-rotorlb) runs RotorLB beside the simulator of the same authors.

## How to run

```console
$ cargo run --release --features mimalloc --example rotornet_2017 -- connections=48 | python3 -I reproductions/rotornet-2017/ideal.py
$ cargo run --release --features mimalloc --example rotornet_2017 -- racks=8 rotors=2 connections=1 | python3 -I reproductions/rotornet-2017/ideal.py racks=8 rotors=2
```

`ideal.py` needs SciPy.
