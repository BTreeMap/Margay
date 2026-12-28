"""the most that two hops can carry, by linear programming, for the pairs of racks that
examples/rotornet_2017.rs prints, and the share of it that RotorLB carries:
  rotornet_2017 [options] | python3 -I ideal.py [racks=16] [rotors=4]
"""

import sys

from scipy.optimize import linprog
from scipy.sparse import lil_matrix

options = dict(option.split("=") for option in sys.argv[1:])
racks, rotors = int(options.get("racks", 16)), int(options.get("rotors", 4))
# of a slot of 200 us: dark for 20, and no packet leaves in the last 3
USABLE = 177 / 200

measured = {}
for line in sys.stdin:
    if line.startswith("pairs "):
        pairs = [tuple(map(int, pair.split("-"))) for pair in line.split()[1:]]
    else:
        name, share = line.rsplit(" ", 1)
        measured[name] = float(share.rstrip("%\n"))

# one variable for each pair and rack on the way, the destination itself for one hop
ways = [(a, way, b) for a, b in pairs for way in range(racks) if way != a]
limits = lil_matrix((racks * racks, len(ways)))
for column, (a, way, b) in enumerate(ways):
    limits[a * racks + way, column] += 1
    if way != b:
        limits[way * racks + b, column] += 1
# of the speed of all hosts: each pair of racks has a circuit in one of `racks` matchings
circuit = USABLE / racks / racks
best = linprog([-1] * len(ways), limits.tocsr(), [circuit] * (racks * racks), method="highs")
assert best.status == 0, best.message
one, two = 100 * len(pairs) * circuit, -100 * best.fun
print(f"connections {len(pairs)}")
print(f"one hop: {measured['one hop']:.2f}% of {one:.2f}%")
print(f"RotorLB: {measured['RotorLB']:.2f}% of {two:.2f}%, {measured['RotorLB'] / two:.3f}")
