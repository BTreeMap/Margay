#!/bin/sh
# SPDX-License-Identifier: MIT
#
# run a list of messages on HomaSimulation, the simulator of Homa's authors.
#
#   reproductions/homa-2018/homasim.sh <messages> <scheduled classes> [cutoffs]
#
# <messages> is what examples/homa_2018.rs writes with write=FILE. cutoffs: the bytes that
# divide the unscheduled classes, as that example prints them, '512 2637 7294'. prints a line
# for each message that arrived, as it does with each=1. first run fetches OMNeT++ and
# HomaSimulation, applies homasim.patch and builds them, in ten minutes on two cores. needs a
# C++ compiler, perl, bison, flex and the headers of expat. HOMA_SIMULATION and OMNETPP name
# other places than target/.
set -eu

commit=ab09ecbf2c61b07271a1d797ff34ef3bacdbe723
# release 4.6.1
kernel=9ffffebc6c1bf97aba318a059f6a991603449686
[ $# -ge 2 ] || { sed -n '6p' "$0" >&2; exit 2; }
root=$(cd "$(dirname "$0")/../.." && pwd)
tree=${HOMA_SIMULATION:-$root/target/homa-simulation}
omnetpp=${OMNETPP:-$root/target/omnetpp}
messages=$(realpath "$1") scheduled=$2 cutoffs=${3:-4294967295}

die() {
    echo "$0: $*" >&2
    exit 1
}

fetch() {
    if [ ! -d "$1/.git" ]; then
        git init -q "$1"
        git -C "$1" fetch -q --depth 1 "$2" "$3"
        git -C "$1" checkout -q FETCH_HEAD
    fi
    [ "$(git -C "$1" rev-parse HEAD)" = "$3" ] || die "$1 is not at $3"
}

# what OMNeT++'s setenv does, which is for bash
export __omnetpp_root_dir="$omnetpp" PATH="$omnetpp/bin:$PATH"
export LD_LIBRARY_PATH="$omnetpp/lib:${LD_LIBRARY_PATH:-}"
simulation=$tree/RpcTransportDesign/OMNeT++Simulation
program=$simulation/homatransport/src/homatransport

if [ ! -e "$omnetpp/built" ]; then
    fetch "$omnetpp" https://github.com/omnetpp/omnetpp "$kernel"
    sed 's/^WITH_PARSIM=yes/WITH_PARSIM=no/' "$omnetpp/configure.user.dist" >"$omnetpp/configure.user"
    (cd "$omnetpp" && NO_TCL=true ./configure && make -j"$(nproc)" MODE=release base) \
        >"$omnetpp/build.log" 2>&1 || die "build failed: $omnetpp/build.log"
    touch "$omnetpp/built"
fi

if [ ! -e "$tree/built" ]; then
    fetch "$tree" https://github.com/PlatformLab/HomaSimulation "$commit"
    git -C "$tree" apply "$root/reproductions/homa-2018/homasim.patch"
    # the parts of INET that it does not use
    without=
    for part in applications/dhcp applications/ethernet applications/generic applications/httptools \
        applications/rtpapp applications/sctpapp applications/tcpapp applications/traci \
        applications/udpapp applications/voip applications/voipstream linklayer/bmac linklayer/csma \
        linklayer/ext linklayer/ideal linklayer/ieee80211 linklayer/lmac linklayer/ppp \
        networklayer/flood networklayer/internetcloud networklayer/ldp networklayer/mpls \
        networklayer/probabilistic networklayer/rsvp_te networklayer/ted networklayer/wiseroute \
        physicallayer power routing transportlayer/rtp transportlayer/tcp transportlayer/tcp_lwip \
        transportlayer/tcp_nsc; do
        without="$without -Xinet/$part"
    done
    # shellcheck disable=SC2086
    (cd "$simulation/inet/src" &&
        opp_makemake -f --deep --make-so -o INET -O out -pINET --no-deep-includes -I. \
            -I../../homatransport/src $without -DWITH_IPv4 -DWITH_IPv6 -DWITH_xMIPv6 -DWITH_UDP \
            -DWITH_ETHERNET &&
        make -j"$(nproc)" MODE=release &&
        cd "$simulation/homatransport" && make makefiles && cd src && make -j"$(nproc)" MODE=release) \
        >"$tree/build.log" 2>&1 || die "build failed: $tree/build.log"
    touch "$tree/built"
fi

cp "$messages" "$simulation/homatransport/sizeDistributions/HostidSizeInterarrival.txt"
cd "$simulation/homatransport/src/dcntopo"
cat >margay.ini <<END
include homaTransportConfig.ini
[Config Messages]
extends = InFileDist
**.host[*].transportScheme.prioLevels = 8
**.host[*].transportScheme.adaptiveSchedPrioLevels = $scheduled
**.host[*].transportScheme.numSendersToKeepGranted = $scheduled
**.host[*].transportScheme.prioResolverPrioLevels = $((8 - scheduled))
**.host[*].transportScheme.unschedPrioResolutionMode = "EXPLICIT"
**.host[*].transportScheme.explicitUnschedPrioCutoff = "$cutoffs"
END
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
"$program" -u Cmdenv -c Messages -r 0 -n ..:../../simulations:../../../inet/src \
    -l ../../../inet/src/INET --result-dir="$work" margay.ini >"$work/out" 2>&1 ||
    die "$(tail -n 5 "$work/out")"
sed -n 's/^message //p' "$work/out"
