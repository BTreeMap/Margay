# SPDX-License-Identifier: MIT
#
# The scenario of margay's examples/appenzeller_2004.rs, written for ns-2.
#
#   ns ns-2.tcl <flows> <buffer> <least> <most> <seed> [tcp] [minrto] [limited] [window]
#
# <flows> long TCP flows share a line of 155 Mb/s behind a buffer of <buffer> packets.
# Round trips are uniform from <least> to <most> ms. Flows start over the first 20 s,
# and the share of the line used is counted from 100 s to 400 s.
# [tcp] is Newreno, Reno or Sack1. [minrto] is the least timeout in seconds, 1.0 unless
# given. [limited] 1 sends a new packet on each of the first two repeated
# acknowledgements (RFC 3042), 0 unless given. [window] is the most a sender may have
# unacknowledged, in packets, 100000 unless given.
#
# Tried on ns-2.35 as Ubuntu 24.04 packages it (ns2 2.35+dfsg-5build2).

if {$argc < 5} {
    puts stderr "usage: ns ns-2.tcl <flows> <buffer> <least> <most> <seed> \[tcp\] \[minrto\] \[limited\] \[window\]"
    exit 2
}
lassign $argv flows buffer least most seed
set tcp [expr {$argc > 5 ? [lindex $argv 5] : "Newreno"}]
set minrto [expr {$argc > 6 ? [lindex $argv 6] : 1.0}]
set limited [expr {$argc > 7 ? [lindex $argv 7] : 0}]
set window [expr {$argc > 8 ? [lindex $argv 8] : 100000}]
set from 100.0
set to 400.0

# a packet is 1,460 bytes of payload and 40 of headers
Agent/TCP set packetSize_ 1460
Agent/TCP set window_ $window
Agent/TCP set minrto_ $minrto
Agent/TCP set singledup_ $limited

set ns [new Simulator]
set rng [new RNG]
$rng seed $seed

set near [$ns node]
set far [$ns node]
set receiver [$ns node]
$ns duplex-link $near $far 155Mb 1ms DropTail
$ns queue-limit $near $far $buffer
$ns duplex-link $far $receiver 1000Mb 1ms DropTail
$ns queue-limit $far $receiver 100000
set monitor [$ns monitor-queue $near $far ""]

for {set flow 0} {$flow < $flows} {incr flow} {
    # a round trip of its own: twice the three cables
    set trip [$rng uniform $least $most]
    set sender [$ns node]
    $ns duplex-link $sender $near 1000Mb [expr {$trip / 2.0 - 2.0}]ms DropTail
    $ns queue-limit $sender $near 100000
    $ns queue-limit $near $sender 100000
    if {$tcp == "Sack1"} {
        set agent [new Agent/TCP/Sack1]
        set sink [new Agent/TCPSink/Sack1]
    } else {
        set agent [new Agent/TCP/$tcp]
        set sink [new Agent/TCPSink]
    }
    $ns attach-agent $sender $agent
    $ns attach-agent $receiver $sink
    $ns connect $agent $sink
    $agent set fid_ $flow
    set source [new Application/FTP]
    $source attach-agent $agent
    $ns at [$rng uniform 0.0 20.0] "$source start"
}

proc mark {} {
    global monitor sent dropped
    set sent [$monitor set pdepartures_]
    set dropped [$monitor set pdrops_]
}

proc finish {} {
    global monitor sent dropped from to
    set packets [expr {[$monitor set pdepartures_] - $sent}]
    set used [expr {$packets * 1500 * 8.0 / (155e6 * ($to - $from)) * 100.0}]
    puts [format "used %.2f%%, %d dropped" $used [expr {[$monitor set pdrops_] - $dropped}]]
    exit 0
}

$ns at $from "mark"
$ns at $to "finish"
$ns run
