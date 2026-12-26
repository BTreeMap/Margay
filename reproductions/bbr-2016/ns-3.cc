// the scenario of examples/bbr_2016.rs on ns-3, with the same arguments behind two dashes:
//   reproductions/ns-3.sh reproductions/bbr-2016/ns-3.cc --cc=TcpBbr --mbps=100 --rtt=100
// --cc and --other: TcpBbr, TcpCubic, TcpLinuxReno or TcpVegas. every segment is acknowledged at once.

#include "ns3/applications-module.h"
#include "ns3/core-module.h"
#include "ns3/internet-module.h"
#include "ns3/network-module.h"
#include "ns3/point-to-point-module.h"
#include "ns3/traffic-control-module.h"

#include <cstdio>
#include <vector>

using namespace ns3;

static std::vector<Ptr<PacketSink>> sinks;
static std::vector<uint64_t> before;
static std::vector<double> cwnd;
static Ptr<QueueDisc> queue;
static const double SEGMENT = 1448;

static void
Cwnd(uint32_t flow, uint32_t, uint32_t now)
{
    cwnd[flow] = now / SEGMENT;
}

static void
Follow(uint32_t node, uint32_t flow)
{
    Config::ConnectWithoutContext("/NodeList/" + std::to_string(node) + "/$ns3::TcpL4Protocol/SocketList/0/CongestionWindow",
                                  MakeBoundCallback(&Cwnd, flow));
}

static void
Line(Time every)
{
    std::printf("%.3f", Simulator::Now().GetSeconds());
    for (size_t flow = 0; flow < sinks.size(); flow++)
    {
        uint64_t done = sinks[flow]->GetTotalRx();
        std::printf(" %.3f %.2f", (done - before[flow]) * 8 / every.GetSeconds() / 1e6, cwnd[flow]);
        before[flow] = done;
    }
    std::printf(" %u\n", queue->GetNPackets());
    Simulator::Schedule(every, &Line, every);
}

int
main(int argc, char* argv[])
{
    std::string cc = "TcpBbr", other = "TcpCubic";
    uint32_t mbps = 100, rtt = 100, packets = 2000, loss = 0, flows = 1, apart = 0, others = 0;
    uint32_t seconds = 60, from = 0, every = 0, seed = 1;
    CommandLine cmd;
    cmd.AddValue("cc", "", cc);
    cmd.AddValue("mbps", "", mbps);
    cmd.AddValue("rtt", "", rtt);
    cmd.AddValue("queue", "", packets);
    cmd.AddValue("loss", "", loss);
    cmd.AddValue("flows", "", flows);
    cmd.AddValue("apart", "", apart);
    cmd.AddValue("others", "", others);
    cmd.AddValue("other", "", other);
    cmd.AddValue("from", "", from);
    cmd.AddValue("seconds", "", seconds);
    cmd.AddValue("every", "", every);
    cmd.AddValue("seed", "", seed);
    cmd.Parse(argc, argv);
    RngSeedManager::SetSeed(seed);
    Config::SetDefault("ns3::TcpSocket::SndBufSize", UintegerValue(1 << 26));
    Config::SetDefault("ns3::TcpSocket::RcvBufSize", UintegerValue(1 << 26));
    Config::SetDefault("ns3::TcpSocket::InitialCwnd", UintegerValue(10));
    Config::SetDefault("ns3::TcpSocket::DelAckCount", UintegerValue(1));
    Config::SetDefault("ns3::TcpSocket::SegmentSize", UintegerValue(SEGMENT));
    Config::SetDefault("ns3::TcpSocketBase::MinRto", TimeValue(MilliSeconds(200)));

    NodeContainer routers;
    routers.Create(2);
    InternetStackHelper internet;
    internet.Install(routers);
    PointToPointHelper slow;
    slow.SetDeviceAttribute("DataRate", DataRateValue(DataRate(uint64_t(mbps) * 1000000)));
    slow.SetChannelAttribute("Delay", TimeValue(MicroSeconds(rtt * 250)));
    slow.SetQueue("ns3::DropTailQueue", "MaxSize", StringValue("1p"));
    NetDeviceContainer middle = slow.Install(routers);
    TrafficControlHelper fifo;
    fifo.SetRootQueueDisc("ns3::FifoQueueDisc", "MaxSize", QueueSizeValue(QueueSize(PACKETS, packets)));
    queue = fifo.Install(middle).Get(0);
    if (loss > 0)
    {
        Ptr<RateErrorModel> random = CreateObject<RateErrorModel>();
        random->SetUnit(RateErrorModel::ERROR_UNIT_PACKET);
        random->SetRate(loss / 1e6);
        middle.Get(1)->SetAttribute("ReceiveErrorModel", PointerValue(random));
    }
    Ipv4AddressHelper address("10.0.0.0", "255.255.255.0");
    address.Assign(middle);
    PointToPointHelper edge;
    edge.SetDeviceAttribute("DataRate", StringValue("1Gbps"));
    edge.SetChannelAttribute("Delay", TimeValue(MicroSeconds(rtt * 125)));
    edge.SetQueue("ns3::DropTailQueue", "MaxSize", StringValue("100000p"));
    for (uint32_t flow = 0; flow < flows + others; flow++)
    {
        NodeContainer ends;
        ends.Create(2);
        internet.Install(ends);
        TypeId control = TypeId::LookupByName("ns3::" + (flow < flows ? cc : other));
        ends.Get(0)->GetObject<TcpL4Protocol>()->SetAttribute("SocketType", TypeIdValue(control));
        address.NewNetwork();
        address.Assign(edge.Install(ends.Get(0), routers.Get(0)));
        address.NewNetwork();
        Ipv4InterfaceContainer far = address.Assign(edge.Install(routers.Get(1), ends.Get(1)));
        BulkSendHelper source("ns3::TcpSocketFactory", InetSocketAddress(far.GetAddress(1), 5000));
        PacketSinkHelper sink("ns3::TcpSocketFactory", InetSocketAddress(Ipv4Address::GetAny(), 5000));
        sinks.push_back(DynamicCast<PacketSink>(sink.Install(ends.Get(1)).Get(0)));
        source.Install(ends.Get(0)).Start(MilliSeconds(flow * apart));
        before.push_back(0);
        cwnd.push_back(0);
        Simulator::Schedule(MilliSeconds(flow * apart) + MicroSeconds(1), &Follow, ends.Get(0)->GetId(), flow);
    }
    Ipv4GlobalRoutingHelper::PopulateRoutingTables();
    if (every > 0)
    {
        Simulator::Schedule(MilliSeconds(every), &Line, MilliSeconds(every));
    }
    std::vector<uint64_t> start(sinks.size());
    Simulator::Schedule(Seconds(from), [&start] {
        for (size_t flow = 0; flow < sinks.size(); flow++)
        {
            start[flow] = sinks[flow]->GetTotalRx();
        }
    });
    Simulator::Stop(Seconds(seconds));
    Simulator::Run();
    for (size_t flow = 0; flow < sinks.size(); flow++)
    {
        uint64_t done = sinks[flow]->GetTotalRx() - start[flow];
        std::printf("flow %zu: %.3f Mb/s\n", flow, done * 8 / 1e6 / (seconds - from));
    }
    Simulator::Destroy();
    return 0;
}
