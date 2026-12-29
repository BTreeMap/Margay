// SPDX-License-Identifier: MIT
//
// The scenario of margay's examples/dctcp_2010.rs, written for ns-3.
//
// N senders and one receiver hang off one router on links of 10 Gb/s. A packet and
// its acknowledgement take 100 us with nothing queued. The router marks a packet
// that finds more than 40 queued toward the receiver. Flows start 7 us apart and
// never end.
//
// Two ways to run it, with reproductions/ns-3.sh:
//   --flows=N                 the queue from 50 ms to 150 ms, one line of numbers
//   --flows=N --time=SECONDS  no tracing: the wall time of SECONDS of simulated time
// --prr=0 cuts a window at once and holds it for a round trip. ns-3's default brings it
// down over that round trip.
// --tcp=reno or --tcp=cubic answers a mark as a loss (RFC 3168), in place of DCTCP.

#include "ns3/applications-module.h"
#include "ns3/core-module.h"
#include "ns3/internet-module.h"
#include "ns3/network-module.h"
#include "ns3/point-to-point-module.h"
#include "ns3/traffic-control-module.h"

#include <algorithm>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <vector>

using namespace ns3;

namespace
{

// packets waiting at the router toward the receiver, the one on the wire not counted:
// in the queue disc and in the device's queue of one
uint32_t g_disc = 0;
uint32_t g_device = 0;
std::vector<std::pair<int64_t, uint32_t>> g_queue;
uint64_t g_cuts = 0;
uint64_t g_losses = 0;
int64_t g_from = 0;
int64_t g_to = 0;

void
Note()
{
    g_queue.emplace_back(Simulator::Now().GetNanoSeconds(), g_disc + g_device);
}

void
Disc(uint32_t, uint32_t now)
{
    g_disc = now;
    Note();
}

void
Device(uint32_t, uint32_t now)
{
    g_device = now;
    Note();
}

void
State(TcpSocketState::TcpCongState_t, TcpSocketState::TcpCongState_t now)
{
    int64_t at = Simulator::Now().GetNanoSeconds();
    if (at <= g_from || at > g_to)
    {
        return;
    }
    if (now == TcpSocketState::CA_CWR)
    {
        g_cuts++;
    }
    else if (now == TcpSocketState::CA_RECOVERY || now == TcpSocketState::CA_LOSS)
    {
        g_losses++;
    }
}

void
Watch()
{
    Config::ConnectWithoutContext("/NodeList/*/$ns3::TcpL4Protocol/SocketList/*/CongState",
                                  MakeCallback(&State));
}

} // namespace

int
main(int argc, char* argv[])
{
    uint32_t flows = 2;
    uint32_t acks = 1;
    double time = 0;
    uint32_t buffer = 1 << 20;
    bool sack = true;
    bool prr = true;
    std::string tcp = "dctcp";
    CommandLine cmd(__FILE__);
    cmd.AddValue("flows", "long flows through the one link", flows);
    cmd.AddValue("acks", "packets a receiver takes before it acknowledges", acks);
    cmd.AddValue("time", "simulated seconds to time without tracing; 0 reads the queue", time);
    cmd.AddValue("buffer", "bytes a sender holds for the application", buffer);
    cmd.AddValue("sack", "selective acknowledgements, as ns-3 has them by default", sack);
    cmd.AddValue("prr", "proportional rate reduction, the default; 0 cuts the window at once", prr);
    cmd.AddValue("tcp", "dctcp, or reno or cubic with the ECN of RFC 3168", tcp);
    cmd.Parse(argc, argv);

    const char* type = tcp == "reno" ? "ns3::TcpLinuxReno" : tcp == "cubic" ? "ns3::TcpCubic" : "ns3::TcpDctcp";
    Config::SetDefault("ns3::TcpL4Protocol::SocketType", StringValue(type));
    if (tcp != "dctcp")
    {
        Config::SetDefault("ns3::TcpSocketBase::UseEcn", StringValue("On"));
    }
    Config::SetDefault("ns3::TcpSocket::SegmentSize", UintegerValue(1460));
    Config::SetDefault("ns3::TcpSocket::InitialCwnd", UintegerValue(2));
    Config::SetDefault("ns3::TcpSocket::DelAckCount", UintegerValue(acks));
    Config::SetDefault("ns3::TcpSocket::SndBufSize", UintegerValue(buffer));
    Config::SetDefault("ns3::TcpSocket::RcvBufSize", UintegerValue(1 << 26));
    Config::SetDefault("ns3::TcpSocketBase::Sack", BooleanValue(sack));
    Config::SetDefault("ns3::TcpL4Protocol::RecoveryType",
                       TypeIdValue(prr ? TcpPrrRecovery::GetTypeId()
                                       : TcpClassicRecovery::GetTypeId()));
    Config::SetDefault("ns3::TcpSocketBase::Timestamp", BooleanValue(false));
    Config::SetDefault("ns3::TcpSocketBase::MinRto", TimeValue(MilliSeconds(10)));
    Config::SetDefault("ns3::TcpDctcp::DctcpShiftG", DoubleValue(1.0 / 16));
    GlobalValue::Bind("ChecksumEnabled", BooleanValue(false));

    // a frame carries 2 bytes of PPP header that margay's does not: the rate is raised
    // by 1502/1500 so that a packet still takes 1.2 us
    PointToPointHelper line;
    line.SetDeviceAttribute("DataRate", StringValue("10013333333bps"));
    line.SetChannelAttribute("Delay", TimeValue(NanoSeconds(24384)));
    line.SetQueue("ns3::DropTailQueue", "MaxSize", StringValue("1p"));

    NodeContainer router(1);
    NodeContainer receiver(1);
    NodeContainer senders(flows);
    InternetStackHelper stack;
    stack.InstallAll();

    // with the one in the device's queue and the one on the wire, an arrival that finds
    // 39 in the queue disc finds 41 at the port, which is more than 40
    TrafficControlHelper marking;
    marking.SetRootQueueDisc("ns3::RedQueueDisc",
                             "MinTh", DoubleValue(39),
                             "MaxTh", DoubleValue(39),
                             "QW", DoubleValue(1),
                             "UseEcn", BooleanValue(true),
                             "UseHardDrop", BooleanValue(false),
                             "Gentle", BooleanValue(false),
                             "MeanPktSize", UintegerValue(1500),
                             "MaxSize", QueueSizeValue(QueueSize("1000p")));
    TrafficControlHelper roomy;
    roomy.SetRootQueueDisc("ns3::FifoQueueDisc", "MaxSize", QueueSizeValue(QueueSize("100000p")));

    Ipv4AddressHelper addresses;
    addresses.SetBase("10.0.0.0", "255.255.255.252");

    NetDeviceContainer down = line.Install(router.Get(0), receiver.Get(0));
    QueueDiscContainer discs = marking.Install(down.Get(0));
    roomy.Install(down.Get(1));
    Ipv4InterfaceContainer sink = addresses.Assign(down);
    addresses.NewNetwork();
    for (uint32_t i = 0; i < flows; i++)
    {
        NetDeviceContainer up = line.Install(senders.Get(i), router.Get(0));
        roomy.Install(up);
        addresses.Assign(up);
        addresses.NewNetwork();
    }
    Ipv4GlobalRoutingHelper::PopulateRoutingTables();

    uint16_t port = 5000;
    PacketSinkHelper taker("ns3::TcpSocketFactory", InetSocketAddress(Ipv4Address::GetAny(), port));
    ApplicationContainer takers = taker.Install(receiver.Get(0));
    takers.Start(Seconds(0));
    BulkSendHelper giver("ns3::TcpSocketFactory", InetSocketAddress(sink.GetAddress(1), port));
    giver.SetAttribute("MaxBytes", UintegerValue(0));
    giver.SetAttribute("SendSize", UintegerValue(64 * 1460));
    for (uint32_t i = 0; i < flows; i++)
    {
        ApplicationContainer one = giver.Install(senders.Get(i));
        // margay's flows start at 7 us times their number; ns-3 needs a time above zero
        one.Start(NanoSeconds(1 + 7000 * int64_t(i)));
    }

    const int64_t packet = 1200; // ns a packet takes on the link
    if (time > 0)
    {
        Simulator::Stop(Seconds(time));
        auto before = std::chrono::steady_clock::now();
        Simulator::Run();
        std::chrono::duration<double> took = std::chrono::steady_clock::now() - before;
        Ptr<PacketSink> got = takers.Get(0)->GetObject<PacketSink>();
        std::printf("flows %u simulated_s %.3f wall_s %.3f events %llu received_bytes %llu\n",
                    flows,
                    time,
                    took.count(),
                    static_cast<unsigned long long>(Simulator::GetEventCount()),
                    static_cast<unsigned long long>(got->GetTotalRx()));
        Simulator::Destroy();
        return 0;
    }

    g_from = 50'000'000;
    g_to = 150'000'000;
    Ptr<QueueDisc> disc = discs.Get(0);
    disc->TraceConnectWithoutContext("PacketsInQueue", MakeCallback(&Disc));
    Ptr<PointToPointNetDevice> device = DynamicCast<PointToPointNetDevice>(down.Get(0));
    device->GetQueue()->TraceConnectWithoutContext("PacketsInQueue", MakeCallback(&Device));
    // after every flow has its socket
    Simulator::Schedule(MilliSeconds(1), &Watch);
    Simulator::Stop(NanoSeconds(g_to));
    Simulator::Run();

    // the queue once for every packet the link can carry, as margay reads it
    std::vector<uint32_t> samples;
    size_t next = 0;
    uint32_t held = 0;
    for (int64_t at = g_from + packet; at <= g_to; at += packet)
    {
        while (next < g_queue.size() && g_queue[next].first <= at)
        {
            held = g_queue[next].second;
            next++;
        }
        samples.push_back(held);
    }
    std::sort(samples.begin(), samples.end());
    double sum = 0;
    for (uint32_t sample : samples)
    {
        sum += sample;
    }
    QueueDisc::Stats stats = disc->GetStats();
    double mean = sum / samples.size();
    // a round trip takes the queue's time too
    double trip = 100.0 + mean * packet / 1e3;
    double between = (g_to - g_from) / 1e3 * flows / std::max<uint64_t>(g_cuts, 1);
    std::printf("flows %u acks %u sack %d prr %d most %u swing %u mean %.3f period %.2f "
                "cuts %llu losses %llu dropped %u marked %u\n",
                flows,
                acks,
                int(sack),
                int(prr),
                samples.back(),
                samples[samples.size() * 99 / 100] - samples[samples.size() / 100],
                mean,
                between / trip,
                static_cast<unsigned long long>(g_cuts),
                static_cast<unsigned long long>(g_losses),
                stats.nTotalDroppedPackets,
                stats.nTotalMarkedPackets);
    Simulator::Destroy();
    return 0;
}
