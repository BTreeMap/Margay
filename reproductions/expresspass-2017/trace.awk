# SPDX-License-Identifier: MIT
#
# the output of examples/expresspass_2017.rs from a trace that networks.tcl left: of the second
# half of US microseconds, or with US=0 of how a second flow joins a first
BEGIN {
    from = US / 2e6
    until = US / 1e6
    sample = from
}
$1 != "r" && US {
    while ($2 >= sample && sample <= until) {
        for (link in queue) if (queue[link] > longest) longest = queue[link]
        sample += 1e-6
    }
    queue[$3] += $1 == "+" ? $6 : -$6
}
$1 == "-" && $2 >= from && $2 < until {
    if ($3 > links) links = $3
    sent[$3] += $6
    if ($5 == "XPASS_DATA" && (got[$8, $3] += $6) > goodput[$8]) goodput[$8] = got[$8, $3]
}
# one link of DELAY microseconds later, and the packet is at its host
$1 == "r" && !US && $5 == "XPASS_DATA" { arrived[int(($2 + (DELAY + 1.23) * 1e-6) * 1e4), $8] += $6 - 78 }
END {
    if (!US) {
        print "us gbps gbps"
        for (at = 99; at < 218; at++)
            printf "%d %.2f %.2f\n", at * 100 - 9900, arrived[at, 0] * 8 / 1e5, arrived[at, 1] * 8 / 1e5
        exit
    }
    for (link = 0; link <= links; link++) {
        used = used sprintf(link ? "%% %.1f" : "%.1f", 100 * sent[link] / ((until - from) * 1.25e9))
    }
    for (flow in goodput) { flows++; sum += goodput[flow]; squares += goodput[flow] ^ 2 }
    printf "%d flows: data take %s%% of the link, queue %.2f KB at most, Jain's index %.3f\n",
        flows, used, longest / 1e3, sum * sum / (flows * squares)
}
