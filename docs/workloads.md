# Workloads

margay draws the sizes of flows from distributions that others have published, and starts flows as a Poisson process at every host. This page says where each distribution was read and how a workload is made from it. The code is `src/model/workload.rs`.

## Flow size distributions

The table lists the distributions in the code. Each is a preset, named for the repository it was read from on 2026-12-25, and the mean is computed as the next section describes.

| Preset | Measured at | Read from | Mean | Largest flow |
| --- | --- | --- | --- | --- |
| `hpcc_2019::WEB_SEARCH` | A web search cluster, for the DCTCP paper | [`WebSearch_distribution.txt`](https://github.com/alibaba-edu/High-Precision-Congestion-Control/tree/master/traffic_gen) of HPCC's authors | 1,711,250 bytes | 30 MB |
| `trafficgenerator_8e7c516::DATA_MINING` | A data mining cluster, for the VL2 paper | [`VL2_CDF.txt`](https://github.com/HKUST-SING/TrafficGenerator/tree/master/conf) of HKUST-SING's traffic generator | 12,658,198 bytes | 1 GB |
| `hpcc_2019::HADOOP` | A Hadoop cluster at Facebook | [`FbHdp_distribution.txt`](https://github.com/alibaba-edu/High-Precision-Congestion-Control/tree/master/traffic_gen) of HPCC's authors | 120,420 bytes | 10 MB |

The README beside HPCC's files says that the first and the third are the ones its paper used. HKUST-SING's `DCTCP_CDF.txt` has the same twelve points as `WebSearch_distribution.txt`. The second column goes by the names of the files and by how pFabric and HPCC describe their workloads. We did not compare the points with the scripts of pFabric's own ns-2 simulations, which we have not found.

## How a size is drawn

A file gives points of a cumulative distribution: a size in bytes, and the share of flows that are no larger. Between two points sizes are spread evenly. HPCC's generator does the same (`custom_rand.py`), and so the mean is the sum over the stretches of half the two sizes times the share of flows between them. A size is never 0 bytes.

How a stretch is filled in matters most where the points are far apart. In `DATA_MINING` the last stretch runs from 100 MB to 1 GB. It holds 2% of the flows and 87% of the bytes.

`FlowSizeCdf::new` takes points of your own. It refuses points that do not start at no flows and end at all of them, points that do not rise, and sizes above 2⁵⁰ bytes.

## How flows arrive

`workload::poisson` makes every host a Poisson source. A flow goes to a host drawn evenly from the others. The load is the share of a host link's rate that the host's flows ask for, so the mean time between two flows of a host is the mean size in bits over the rate times the load. HPCC's generator defines load the same way.

At half load on 10 Gb/s, a host starts a web search flow every 2.738 ms on average. That is 365 flows a second for a host and 52,593 for the 144 hosts of pFabric's network. A test checks the count and the bytes asked for.

## The same on every machine

A workload is computed in integers, so that a seed gives the same flows on x86-64 and on ARM64. A test pins one workload on both.

The times between flows come from von Neumann's method ("Various techniques used in connection with random digits", 1951, which we did not open). It compares uniform numbers and takes no logarithm: a first number is kept if the falling run it starts has odd length, and every run of even length adds one mean. A test checks the mean, the mean square and the share above the mean over 100,000 times.

## The network of pFabric

`LeafSpine` builds two tiers: every leaf switch has a link to every spine, and hosts attach to the leaves. pFabric's network is 9 leaves, 4 spines and 16 hosts a leaf, with 10 Gb/s to hosts and 40 Gb/s between switches. A test sends one segment under one leaf and one over a spine and checks both times against arithmetic done by hand.

## What is not here

- The two other files of HPCC's authors, `AliStorage2019.txt` and `GoogleRPC2008.txt`. The five workloads of the Homa paper are read from the files of its authors by [`examples/homa_2018.rs`](../reproductions/homa-2018/README.md).
- Incast, requests with responses, and flows between chosen racks.
- Completion times by flow size, which every result in [reproductions](../reproductions/README.md#next) reports.
