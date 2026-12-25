# trafficgenerator-8e7c516

HKUST-SING's TrafficGenerator, <https://github.com/HKUST-SING/TrafficGenerator>, at commit `8e7c51680890`. Read on 2026-12-25: the directory `conf`.

| Preset | Value | Where it stands |
| --- | --- | --- |
| `DATA_MINING` | 13 points, a mean of 12,658,198 bytes, 1 GB at most | `VL2_CDF.txt` |

The file is named for the VL2 paper, whose data mining cluster pFabric simulates. We did not compare its points with the scripts of pFabric's own simulations, which we have not found. `DCTCP_CDF.txt` in the same directory has the twelve points of `hpcc-2019`'s `WEB_SEARCH`.

The last stretch runs from 100 MB to 1 GB. It holds 2% of the flows and 87% of the bytes, so how sizes are spread within it decides the mean.
