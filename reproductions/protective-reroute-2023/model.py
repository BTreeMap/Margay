#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""Section 3 of "Improving Network Availability with Protective ReRoute" as a model without a
network. takes the options of examples/protective_reroute_2023.rs and prints the same lines.

every segment and every ACK gets through with a fixed chance while the fault lasts. an RTO tries
the way there again, and from the second duplicate on each tries the way back again.
"""

import math
import random
import sys

options = {"forward": 50, "reverse": 0, "rto": 500, "spread": 60, "jitter": 1000,
           "timeout": 2000, "until": 40, "connections": 200000, "seed": 1}
for word in sys.argv[1:]:
    name, value = word.split("=")
    if name not in options:
        sys.exit(f"no option {name}")
    options[name] = int(value)

draw = random.Random(options["seed"])
times = [2, 5, 10, 20, 39, 60, 80, 100, 200, 400]
failed = [0] * len(times)
for _ in range(options["connections"]):
    start = now = draw.uniform(0, options["jitter"] / 1000)
    rto = options["rto"] / 1000 * math.exp(options["spread"] / 100 * draw.gauss(0, 1))
    back, arrived = draw.random() * 100 >= options["reverse"], 0
    while now < times[-1]:
        over = now >= options["until"]
        if over or draw.random() * 100 >= options["forward"]:
            arrived += 1
            if arrived > 2:
                back = draw.random() * 100 >= options["reverse"]
            if over or back:
                break
        now, rto = now + rto, min(2 * rto, 60)
    for place, time in enumerate(times):
        failed[place] += start + options["timeout"] / 1000 <= time < now
for time, count in zip(times, failed):
    print(f"{time:3} s: {100 * count / options['connections']:5.2f}%")
