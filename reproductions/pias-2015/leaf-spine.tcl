# SPDX-License-Identifier: MIT
#
# the flows of a file in the authors' ns-2, on the network of their scripts/spine_empirical.tcl.
#   ns leaf-spine.tcl <flows> <out>
# a line of <flows> is `id seconds 0 0 packets 0 0 from to`, one of <out> is
# `id seconds timeouts`. from the environment:
#   LIB     their scripts/tcp-common-opt.tcl
#   SCHEME  pias, dctcp or l2dct, or pfabric, or las: pFabric by the bytes a flow has sent
#   AFTER   the packets after which a flow of pias goes to the next class
#   HOST    seconds that a host adds to each link
#   QUEUE   packets of a port, and one more than a window may have
#   MARK    packets of a port above which it marks
#   FIRST   packets of the first window
#   RTO     seconds
#   PROBE   timeouts in a row after which pfabric and las are in probe mode, 0 for never

foreach name {LIB SCHEME AFTER HOST QUEUE MARK FIRST RTO PROBE} { set $name $env($name) }
source $LIB
lassign $argv flows out
set mss 1460
set ranked [expr {$SCHEME in {pfabric las}}]
set queue [expr {$ranked ? "DropTail" : "Priority"}]

set ns [new Simulator]
Agent/TCP set ecn_ 1
Agent/TCP set old_ecn_ 1
Agent/TCP set packetSize_ $mss
Agent/TCP set slow_start_restart_ true
Agent/TCP set windowOption_ 0
Agent/TCP set minrto_ $RTO
Agent/TCP set maxrto_ 64
Agent/TCP set rtxcur_init_ $RTO
Agent/TCP set tcpTick_ 0.000001
Agent/TCP set window_ 1000000
Agent/TCP set windowInit_ $FIRST
Agent/TCP set maxcwnd_ [expr {$QUEUE - 1}]
Agent/TCP set ecnhat_ true
Agent/TCP set ecnhat_g_ 0.0625
Agent/TCP set lldct_ [expr {$SCHEME eq "l2dct"}]
Agent/TCP set lldct_w_min_ 0.125
Agent/TCP set lldct_w_max_ 2.5
Agent/TCP set lldct_size_min_ 204800
Agent/TCP set lldct_size_max_ 1048576
Agent/TCP/FullTcp set segsize_ $mss
Agent/TCP/FullTcp set spa_thresh_ 0
Agent/TCP/FullTcp set nodelay_ true
Agent/TCP/FullTcp set segsperack_ 1
Agent/TCP/FullTcp set interval_ 0.000006
Agent/TCP/FullTcp set prio_scheme_ [expr {$SCHEME eq "las" ? 3 : 2}]
Agent/TCP/FullTcp set dynamic_dupack_ 1000000
Agent/TCP/FullTcp set prob_cap_ $PROBE
Agent/TCP/FullTcp/Sack set clear_on_timeout_ false
Agent/TCP/FullTcp/Sack set sack_rtx_threshmode_ 2
Agent/TCP/FullTcp set enable_pias_ [expr {!$ranked}]
Agent/TCP/FullTcp set pias_debug_ false
Agent/TCP/FullTcp set pias_prio_num_ [expr {[llength $AFTER] + 1}]
for {set i 0} {$i < 7} {incr i} {
    set packets [lindex $AFTER $i]
    Agent/TCP/FullTcp set pias_thresh_$i [expr {$packets eq "" ? 0 : $packets * $mss}]
}
set myAgent Agent/TCP/FullTcp/Sack/MinTCP

Queue set limit_ $QUEUE
Queue/DropTail set queue_in_bytes_ true
Queue/DropTail set mean_pktsize_ 1500
Queue/DropTail set drop_prio_ true
Queue/DropTail set deque_prio_ true
Queue/DropTail set keep_order_ true
Queue/Priority set queue_num_ [expr {[llength $AFTER] + 1}]
Queue/Priority set thresh_ $MARK
Queue/Priority set mean_pktsize_ 1500
Queue/Priority set marking_scheme_ 2

$ns rtproto DV
Agent/rtProto/DV set advertInterval 1000
Node set multiPath_ 1
for {set i 0} {$i < 144} {incr i} { set host($i) [$ns node] }
for {set i 0} {$i < 9} {incr i} { set leaf($i) [$ns node] }
for {set i 0} {$i < 4} {incr i} { set spine($i) [$ns node] }
foreach where {nic fabric last} { set $where {} }
for {set i 0} {$i < 144} {incr i} {
    set to $leaf([expr {$i / 16}])
    $ns duplex-link $host($i) $to 10Gb [expr {$HOST + 0.0000002}] $queue
    lappend nic [$ns monitor-queue $host($i) $to ""]
    lappend last [$ns monitor-queue $to $host($i) ""]
}
for {set i 0} {$i < 9} {incr i} {
    for {set j 0} {$j < 4} {incr j} {
        $ns duplex-link $leaf($i) $spine($j) 40Gb 0.0000002 $queue
        lappend fabric [$ns monitor-queue $leaf($i) $spine($j) ""]
        lappend fabric [$ns monitor-queue $spine($j) $leaf($i) ""]
    }
}
proc sum {counter ports} {
    set sum 0
    foreach port $ports { set sum [expr {$sum + [$port set $counter]}] }
    return $sum
}
proc dropped {ports} {
    global nic
    set percent [expr {100.0 * [sum bdrops_ $ports] / [sum barrivals_ $nic]}]
    return "[sum pdrops_ $ports] packets ([format %.2f $percent]% of all bytes)"
}

# as `Agent_Aggr_pair` of their script, but with the flows of the file: a flow goes over a
# connection between its hosts that has none, or over a new one
Class Flow
Flow instproc done {pair bytes seconds rate timeouts} {
    global log idle left nic fabric last
    $self instvar id from to connection
    puts $log "$id [format %.12f $seconds] $timeouts"
    lappend idle($from,$to) $connection
    if {[incr left -1] == 0} {
        close $log
        puts "dropped [dropped $nic] in hosts, [dropped $fabric] in the fabric and [dropped $last] at the last hop"
        exit 0
    }
}
Flow instproc started {} { return }
set fid 0
proc connect {from to} {
    global host fid
    set connection [new TCP_pair]
    $connection setup $host($from) $host($to)
    $connection setfid [incr fid]
    $connection set_debug_mode 0
    return $connection
}
proc arrive {id packets from to} {
    global idle mss
    set flow [new Flow]
    if {[llength $idle($from,$to)] == 0} {
        lappend idle($from,$to) [connect $from $to]
    }
    set connection [lindex $idle($from,$to) 0]
    set idle($from,$to) [lrange $idle($from,$to) 1 end]
    foreach name {id from to connection} { $flow set $name [set $name] }
    $connection set_fincallback $flow done
    $connection set_startcallback $flow started
    $connection start [expr {$packets * $mss}]
}

# `start` of their script reads them
set sim_end 1000000000
set flow_gen 0
set log [open $out w]
set file [open $flows]
set lines [split [string trim [read $file]] "\n"]
close $file
set left [llength $lines]
set jitter [new RNG]
$jitter seed 5251
foreach line $lines {
    lassign $line id at - - packets - - from to
    if {![info exists idle($from,$to)]} {
        set connection [connect $from $to]
        set idle($from,$to) [list $connection]
        $ns at [expr {0.1 + [$jitter uniform 0 0.5]}] "$connection warmup 5"
    }
    $ns at [expr {1.0 + $at}] "arrive $id $packets $from $to"
}
$ns run
