# SPDX-License-Identifier: MIT
#
# N long DCTCP flows over one link of 10 Gb/s, as margay's examples/dctcp_2010.rs, written for
# ns-2 with the DCTCP of its authors.
#
#   ns ns-2.tcl <flows>
#
# prints the maximum queue, the range from its 1st to its 99th percentile, both in packets, and
# the time between 2 window reductions of a flow, in RTTs with the mean queueing delay, all
# from 50 to 150 ms.
#
# the ns-2 of reproductions/pias-2015/ns-2.sh, which builds it as target/ns2-pias/ns. its code
# of TCP is that of DCTCP's first author, and the options below are those of the scripts there.

if {$argc != 1} {
    puts stderr "usage: ns ns-2.tcl <flows>"
    exit 2
}
set flows [lindex $argv 0]

Agent/TCP set ecn_ 1
Agent/TCP set old_ecn_ 1
Agent/TCP set packetSize_ 1460
Agent/TCP/FullTcp set segsize_ 1460
Agent/TCP/FullTcp set spa_thresh_ 0
Agent/TCP/FullTcp set nodelay_ true
Agent/TCP/FullTcp set segsperack_ 1
Agent/TCP set windowOption_ 0
Agent/TCP set tcpTick_ 0.000001
Agent/TCP set minrto_ 0.01
Agent/TCP set rtxcur_init_ 0.01
Agent/TCP set window_ 1000000
Agent/TCP set windowInit_ 2
Agent/TCP set ecnhat_ true
Agent/TCPSink set ecnhat_ true
Agent/TCP set ecnhat_g_ 0.0625

Queue set limit_ 1000
Queue/RED set bytes_ false
Queue/RED set queue_in_bytes_ true
Queue/RED set mean_pktsize_ 1500
Queue/RED set setbit_ true
Queue/RED set gentle_ false
Queue/RED set q_weight_ 1.0
Queue/RED set thresh_ 40
Queue/RED set maxthresh_ 40
# above the thresholds the probability is 1, and RED marks only below mark_p_
Queue/RED set mark_p_ 2.0

set ns [new Simulator]
set switch [$ns node]
set receiver [$ns node]
# four cables and two packets and two ACKs on the wire: 100 us
set cable 24.384us
$ns duplex-link $switch $receiver 10Gb $cable RED
set queue [$ns monitor-queue $switch $receiver ""]
for {set i 0} {$i < $flows} {incr i} {
    set sender [$ns node]
    $ns duplex-link $sender $switch 10Gb $cable RED
    set tcp($i) [new Agent/TCP/FullTcp/Sack]
    set sink [new Agent/TCP/FullTcp/Sack]
    $ns attach-agent $sender $tcp($i)
    $ns attach-agent $receiver $sink
    $ns connect $tcp($i) $sink
    $sink listen
    set ftp [new Application/FTP]
    $ftp attach-agent $tcp($i)
    $ns at [expr {$i * 0.000007}] "$ftp start"
}

proc reductions {} {
    global tcp
    set sum 0
    foreach i [array names tcp] {
        incr sum [$tcp($i) set necnresponses_]
    }
    return $sum
}

# the queue once for every packet the link can carry
proc sample {} {
    global ns queue samples
    lappend samples [expr {int([$queue set size_]) / 1500}]
    $ns at [expr {[$ns now] + 0.0000012}] sample
}

proc finish {} {
    global flows samples before
    set sorted [lsort -integer $samples]
    set count [llength $sorted]
    set low [lindex $sorted [expr {$count / 100}]]
    set high [lindex $sorted [expr {$count * 99 / 100}]]
    set sum 0
    foreach sample $sorted {
        incr sum $sample
    }
    set rtt [expr {100.0 + 1.2 * $sum / $count}]
    set period [expr {100000.0 * $flows / ([reductions] - $before) / $rtt}]
    puts [format "%d %d %d %.2f" $flows [lindex $sorted end] [expr {$high - $low}] $period]
    exit 0
}

$ns at 0.05 "set before \[reductions\]; sample"
$ns at 0.15 finish
$ns run
