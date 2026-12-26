# SPDX-License-Identifier: MIT
#
# The scenario of margay's examples/enachescu_2006.rs, written for ns-2.
#
#   ns ns-2.tcl <flows> <link> <buffer> <access> <window> <from> <to> <seed>
#
# <flows> long TCP NewReno flows share a link of <link> Mb/s behind a buffer of <buffer>
# packets of 1,000 bytes, each behind an access link of <access> Mb/s, with at most <window>
# packets in flight. RTTs are evenly from 80 to 120 ms. Flows start over the first 10 s.
# Prints the share of the link in use from <from> to <to> seconds.
#
# Tried on ns-2.35 as Ubuntu 24.04 packages it (ns2 2.35+dfsg-5build2).

if {$argc != 8} {
    puts stderr "usage: ns ns-2.tcl <flows> <link> <buffer> <access> <window> <from> <to> <seed>"
    exit 2
}
lassign $argv flows link buffer access window from to seed

Agent/TCP set packetSize_ 960
Agent/TCP set window_ $window
Agent/TCP set minrto_ 1.0
Agent/TCP set singledup_ 0

set ns [new Simulator]
set rng [new RNG]
$rng seed $seed
set near [$ns node]
set far [$ns node]
$ns duplex-link $near $far ${link}Mb 1ms DropTail
# DropTail keeps one packet less than its limit
$ns queue-limit $near $far [expr {$buffer + 1}]
$ns queue-limit $far $near 1000000
set monitor [$ns monitor-queue $near $far ""]
set wide [expr {$link > $access ? $link : $access}]

for {set flow 0} {$flow < $flows} {incr flow} {
    set rtt [expr {80.0 + 40.0 * ($flow + 0.5) / $flows}]
    set sender [$ns node]
    set receiver [$ns node]
    $ns duplex-link $sender $near ${access}Mb [expr {$rtt / 2.0 - 2.0}]ms DropTail
    $ns queue-limit $sender $near 1000000
    $ns duplex-link $far $receiver ${wide}Mb 1ms DropTail
    $ns queue-limit $far $receiver 1000000
    set agent [new Agent/TCP/Newreno]
    set sink [new Agent/TCPSink]
    $ns attach-agent $sender $agent
    $ns attach-agent $receiver $sink
    $ns connect $agent $sink
    $agent set fid_ $flow
    set source [new Application/FTP]
    $source attach-agent $agent
    $ns at [$rng uniform 0.0 10.0] "$source start"
}

proc mark {} {
    global monitor sent
    set sent [$monitor set pdepartures_]
}

proc finish {} {
    global monitor sent from to link
    set packets [expr {[$monitor set pdepartures_] - $sent}]
    puts [format "%.3f" [expr {$packets * 8000.0 / ($link * 1e6 * ($to - $from))}]]
    exit 0
}

$ns at $from mark
$ns at $to finish
$ns run
