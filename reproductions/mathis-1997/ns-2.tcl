# SPDX-License-Identifier: MIT
#
# One long NewReno flow over a link that loses packets at random, as in margay's
# examples/mathis_1997.rs with `chance`, written for ns-2.
#
#   ns ns-2.tcl <one_in> <every> <one-way delay> <seconds> <seed>
#
# One packet in <one_in> is lost. The receiver acknowledges every packet if <every> is 1, and
# every second one if it is 2. The delay is in ms. Prints C, which is the number of segments
# acknowledged per RTT times the root of the loss rate, after a tenth of the time.
#
# Tried on ns-2.35 as Ubuntu 24.04 packages it (ns2 2.35+dfsg-5build2).

if {$argc != 5} {
    puts stderr "usage: ns ns-2.tcl <one_in> <every> <one-way delay> <seconds> <seed>"
    exit 2
}
lassign $argv one_in every delay seconds seed

Agent/TCP set packetSize_ 1460
Agent/TCP set window_ 1000000
Agent/TCP set minrto_ 1.0
# as margay has them: every ACK is a sample of the RTT and ends the backoff of the RTO, and
# there is no limited transmit
Agent/TCP set tcpTick_ 0.000001
Agent/TCP set rtxcur_init_ 1.0
Agent/TCP set timestamps_ true
Agent/TCP set ts_option_size_ 0
Agent/TCP set ts_resetRTO_ true
Agent/TCPSink set ts_echo_rfc1323_ true
Agent/TCP set singledup_ 0
Agent/TCPSink/DelAck set interval_ 40ms

set ns [new Simulator]
set rng [new RNG]
$rng seed $seed
set sender [$ns node]
set receiver [$ns node]
$ns duplex-link $sender $receiver 100000Mb ${delay}ms DropTail
$ns queue-limit $sender $receiver 1000000
$ns queue-limit $receiver $sender 1000000

set losses [new ErrorModel]
$losses unit pkt
$losses set rate_ [expr {1.0 / $one_in}]
set chance [new RandomVariable/Uniform]
$chance use-rng $rng
$losses ranvar $chance
$losses drop-target [new Agent/Null]
$ns lossmodel $losses $sender $receiver

set tcp [new Agent/TCP/Newreno]
set sink [new [expr {$every == 1 ? "Agent/TCPSink" : "Agent/TCPSink/DelAck"}]]
$ns attach-agent $sender $tcp
$ns attach-agent $receiver $sink
$ns connect $tcp $sink
set source [new Application/FTP]
$source attach-agent $tcp
$ns at 0.0 "$source start"

set from [expr {$seconds / 10.0}]
proc begin {} {
    global tcp acked
    set acked [$tcp set ack_]
}
proc report {} {
    global tcp acked seconds from delay one_in
    set trips [expr {($seconds - $from) / (2.0 * $delay / 1000)}]
    puts [format "C %.3f, %d timeouts" [expr {([$tcp set ack_] - $acked) / $trips / sqrt($one_in)}] [$tcp set nrexmit_]]
    exit 0
}
$ns at $from begin
$ns at $seconds report
$ns run
