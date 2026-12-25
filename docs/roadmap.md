# Roadmap

Nothing here has a date. The order is the order of work. Terms are defined in [design.md](design.md).

1. An executor that delivers a node's events in batches, as far ahead as its incoming delays allow, and runs nodes on several threads. Its results are checked against the sequential executor by digest. [performance.md](performance.md) has the measurements that put it first.
2. UET with NSCC as the first real transport, written from the text of UE 1.1. The first comparison is with uet-htsim on one topology and one traffic pattern, and each difference is traced to the specification.
3. The C binding and the ASTRA-sim backend, so that a Chakra workload runs on the models of step 2.
4. The measurement of cost per packet-hop against htsim and ns-3 on the same machine.
5. Proofs in Verus, in the order given under [Proofs](design.md#proofs), once steps 1 to 4 have stopped changing the kernel's interface.
6. More models: a buffer shared between ports, MRC, link layer retry and credit-based flow control, RCCC, and RoCEv2 with DCQCN and PFC, which is the baseline the MRC paper compares against.
