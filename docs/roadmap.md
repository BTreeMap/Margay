# Roadmap

Nothing here has a date. The order is the order of work. Terms are defined in [design.md](design.md).

1. Port and switch models, and UET with NSCC as the first transport, written from the text of UE 1.1. The first comparison is with uet-htsim on one topology and one traffic pattern, and each difference is traced to the specification.
2. The C binding and the ASTRA-sim backend, so that a Chakra workload runs on the models of step 1.
3. The first measurement of cost per packet-hop, against htsim and ns-3 on the same machine.
4. Proofs of the kernel in Verus, in the order given under [Proofs](design.md#proofs), once steps 1 to 3 have stopped changing the kernel's interface.
5. A parallel executor, designed from what step 3 and [performance.md](performance.md) measure, and written together with its proof.
6. More models: MRC, link layer retry and credit-based flow control, RCCC, and RoCEv2 with DCQCN and PFC, which is the baseline the MRC paper compares against.
