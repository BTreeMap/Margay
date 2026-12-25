# Roadmap

Nothing here has a date. The order is the order of work. Terms are defined in [design.md](design.md).

## When margay can be relied on

A simulator can be relied on when it gives the results that are already known. The bar is 30 to 50 results from papers that others build on, each reproduced on margay. None is reproduced yet.

A reproduction takes a claim that a paper's authors tested on ns-2, ns-3, htsim or OMNeT++. It runs the paper's scenario on margay and reports margay's numbers beside the published ones. Where the original simulator still builds, it also reports a new run of that simulator on the same scenario. A difference is traced to its cause, and the cause is written down with the result.

Parameters that describe hardware come from sources of 2026 where such sources exist: link rates, cable lengths, the time a switch takes inside, buffer sizes. Each set is a named value in the code with its source beside it, and a user can replace every one.

## Order of work

1. The first reproduction: NDP ([SIGCOMM 2017](https://doi.org/10.1145/3098822.3098825)) against [htsim](https://github.com/Broadcom/csg-htsim), which has an NDP model. NDP comes first because it trims packets and sends each on its own path, as UET and MRC do. With it come what every reproduction needs: fat-tree and leaf-spine topologies, flow arrivals drawn from published size distributions, and completion times by flow size.
2. An executor that delivers a node's events in batches, as far ahead as its incoming delays allow, and runs nodes on several threads. Its results are checked against the sequential executor by digest. [performance.md](performance.md) has the measurements that ask for it.
3. The classic results, chosen by a literature search for papers whose simulator code is public: the transports and queues they need, each with its reproduction.
4. UET with NSCC, written from the text of UE 1.1 and compared with uet-htsim. Each difference is traced to the specification.
5. A comparison with ns-3 and htsim on one scenario and one machine: the results each gives, the cost per packet-hop, and what each guarantees about repeating a run.
6. The C binding and the ASTRA-sim backend, so that a Chakra workload runs on these models.
7. Proofs in Verus, in the order given under [Proofs](design.md#proofs), once the steps above have stopped changing the kernel's interface.
8. More models: a buffer shared between ports, MRC, link layer retry and credit-based flow control, RCCC, and RoCEv2 with DCQCN and PFC, which is the baseline the MRC paper compares against.
