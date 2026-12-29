# SPDX-License-Identifier: MIT
#
# The scenario of margay's examples/vasudevan_2009.rs, written for ns-2.
#
#   ns ns-2.tcl <servers> <rto> <blocks> <buffer> <seed> [overhead] [tcp]
#
# A client asks <servers> servers for equal parts of a block of 1 MB, and for the next one
# once all have arrived. All have 1 Gb/s at one switch with room for <buffer> packets of
# 1,500 bytes a port, and an RTT of 100 us. <rto> is the least RTO in seconds. A server
# answers after up to 20 us, and one connection carries its answers. [overhead] is a random
# time in seconds, up to which each packet waits before it leaves, 0 unless given. [tcp] is
# Newreno unless given. Prints the goodput in Mb/s.
#
# Tried on ns-2.35 as Ubuntu 24.04 packages it (ns2 2.35+dfsg-5build2).

if {$argc < 5} {
    puts stderr "usage: ns ns-2.tcl <servers> <rto> <blocks> <buffer> <seed> \[overhead\] \[tcp\]"
    exit 2
}
lassign $argv servers rto blocks buffer seed
set overhead [expr {$argc > 5 ? [lindex $argv 5] : 0}]
set kind [expr {$argc > 6 ? [lindex $argv 6] : "Newreno"}]
set part [expr {int(ceil(1000000.0 / $servers / 1460))}]

Agent/TCP set packetSize_ 1460
Agent/TCP set window_ 100000
Agent/TCP set minrto_ $rto
Agent/TCP set tcpTick_ 0.000001
Agent/TCP set overhead_ $overhead
# as margay has them: <rto> is the first RTO too, every ACK is a sample of the RTT and ends the
# backoff of the RTO, and there is no limited transmit
Agent/TCP set rtxcur_init_ $rto
Agent/TCP set timestamps_ true
Agent/TCP set ts_option_size_ 0
Agent/TCP set ts_resetRTO_ true
Agent/TCPSink set ts_echo_rfc1323_ true
Agent/TCP set singledup_ 0

set ns [new Simulator]
set rng [new RNG]
$rng seed $seed
set switch [$ns node]
set client [$ns node]
# four links of this, a packet of 1,500 bytes and one of 40 on two each: 100 us
set delay 18.84us
$ns duplex-link $switch $client 1000Mb $delay DropTail
# DropTail keeps one packet less than its limit
$ns queue-limit $switch $client [expr {$buffer + 1}]
$ns queue-limit $client $switch 100000
for {set i 0} {$i < $servers} {incr i} {
    set server [$ns node]
    $ns duplex-link $server $switch 1000Mb $delay DropTail
    $ns queue-limit $server $switch 100000
    $ns queue-limit $switch $server 100000
    set tcp($i) [new Agent/TCP/$kind]
    set sink [new [expr {$kind == "Sack1" ? "Agent/TCPSink/Sack1" : "Agent/TCPSink"}]]
    $ns attach-agent $server $tcp($i)
    $ns attach-agent $client $sink
    $ns connect $tcp($i) $sink
}

set done 0
proc ask {} {
    global ns tcp servers part rng
    # a request takes about half an RTT to a server
    for {set i 0} {$i < $servers} {incr i} {
        $ns after [expr {50e-6 + [$rng uniform 0 20e-6]}] "$tcp($i) advanceby $part"
    }
    $ns after 100e-6 look
}
proc look {} {
    global ns tcp servers part done blocks
    set want [expr {($done + 1) * $part}]
    for {set i 0} {$i < $servers} {incr i} {
        # the number of the last packet acknowledged, from 0 on
        if {[$tcp($i) set ack_] < $want - 1} {
            $ns after 20e-6 look
            return
        }
    }
    incr done
    if {$done < $blocks} {
        ask
        return
    }
    puts [format "%.0f" [expr {$done * $servers * $part * 1460 * 8.0 / [$ns now] / 1e6}]]
    exit 0
}
$ns at 0.0 ask
$ns run
