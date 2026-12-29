# Proofs

[Verus](https://github.com/verus-lang/verus) proves 2 properties of margay, for the functions that run and for all 64-bit values:

- No message arrives late in the parallel executor, that is, with a timestamp that its receiver has already passed (`src/kernel/bounds.rs`).
- Where a port sends packets without a look at its queue, no packet can find or leave so much there that it would be marked, trimmed or dropped (`src/model/port/short.rs`).

CI repeats the proofs on every change.

```console
$ proofs/verify.sh
47 verified, 0 errors
```

Building or using margay does not need Verus.

## What a result rests on

The table lists what has to hold for a parallel run to be right, and why we believe it.

| Property | Basis |
| --- | --- |
| No message arrives late in `Parallel` | proved, for edges that pass a check before the run |
| A message is put with the pass that covers its arrival, and a visit is told the first and the last time that it is for | proved, also that nothing overflows. The loops that use these functions are tested, and the timing wheel against an ordered map |
| `Parallel` gives the events, trace and checksum of `Sequential` | tested: every test runs on `Sequential` and on `Parallel` with 1, 2 and 3 threads |
| `Sequential` delivers everything once and in order | by reading its 200 lines |
| Every node is visited when it has something to do | tested in the same way, and in debug builds checked where a run stops |
| A switch that serves its ports one after the other behaves like one that does all in order of time | tested: `Sequential` does all in order of time. 400 random networks have all kinds of queues, shared buffers, PFC, losses, outages and circuits. In debug builds a shared buffer is compared with the queues after every visit |
| A node in 2 parts behaves like the whole one | tested on nodes that mix all they get into one number, and on 4 networks of switches |
| A port that does not look at a short queue behaves like one that does | proved, from the longest wait and the largest packet. That the port gets these right is tested on 600 ports under load |
| A message respects the minimum delay and the order of its edge | checked on every send, by functions that are proved for all 64-bit values |
| The input is well formed | checked before the first event |
| What a node does depends only on its state and on what comes in, and not on where its visits end | the first is assumed. The second holds for every `Handler`, and is tested for switches: `Sequential` visits a node for one time only, and `Parallel` for many. Lints forbid the wall clock, the environment, thread-local state and hash maps with random order |
| A model follows its specification or its hardware | measured in the [reproductions](../reproductions/README.md) |

## The argument

`Parallel` advances nodes in passes, by a step L each. Not all are equally far. A node has a lag, the time by which it is behind the nodes that run furthest. If a pass goes from the hosts to the leaves to the spines, the spines have none, a leaf has the delay from a leaf to a spine, and a host has that from a host to a spine.

After p passes a node with lag g has done everything before p × L - g. Call this time run(p). A message that a node sends in the next pass leaves at run(p) or later, so over an edge with delay d it arrives at run(p) + d or later. By then its receiver has had p passes, or p + 1 if a pass visits it before the sender. The edge is safe if run(p) + d of the sender is not less than what the receiver has run. Both sides grow by L per pass, so this is one comparison for all passes: the lag of the sender must not exceed that of the receiver plus d, or if the receiver comes first, the lag plus L must not.

A node in parts has a lag for each, and what one part passes on to the next goes over an edge with a delay of 0. `Parallel` makes this comparison for every edge before a run and refuses a plan that fails. The code that makes the plan is long, and it does not have to be trusted: an error in it stops the run or slows it down, but cannot make it wrong.

The number of the pass that covers a time is a quotient. The kernel needs it for every message, and gets it from 2 multiplications and a comparison, because a division takes longer. That this is the quotient for all 64-bit values is part of the proof.

This is conservative synchronization as Chandy and Misra describe it ([Misra's survey](https://doi.org/10.1145/6462.6485), 1986). After 2 literature searches we know of no earlier machine-checked proof of a parallel simulation kernel.

## Short queues

A port computes when each packet of a visit leaves before it sends any of them ([design.md](design.md#switches)). If all packets are of one class, it knows the longest wait W and the largest packet B. A class is first in, first out, so all that a packet finds in the queue leaves before it does, and is no more than the link can send in W. What a packet leaves behind is no more than that and one packet, the last to come. Another packet can be on the wire, and a packet counts itself. So no queue length that matters is more than what the link sends in W, plus 2B.

Times are whole picoseconds, and each is rounded down. A sum over n packets can thus be up to n ps too short. The port skips its queue only if W, the time of 2B and n ps are together less than the time that the link takes for the lowest threshold of the class. The proof is by induction over the packets, for any arrivals and sizes and any time that other classes take in between.

## Trust in Verus

The proofs rely on Verus and the Z3 solver. Verus is young. Three ways to prove `false` with it were reported from October to December 2026 ([3029](https://github.com/verus-lang/verus/issues/3029), [3035](https://github.com/verus-lang/verus/issues/3035), [3766](https://github.com/verus-lang/verus/issues/3766)), and the pinned release has the fixes for all 3. The first proof is integer arithmetic without recursion, collections or traits. The second also needs induction over a sequence.

There are 2 checks against a prover that accepts too much. The script replaces the claims of the theorems by false ones and requires Verus to reject each. Unit tests check the same statements by enumeration for small numbers, without Verus.
