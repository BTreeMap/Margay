// SPDX-License-Identifier: MIT
//
// ASTRA-sim on margay: its workloads and collectives, with margay as the network. takes the
// options of its ns-3 frontend. --network-configuration is a topology file, and
// --transport and --seed go to margay

#include "margay.h"

#include <astra-sim/common/AstraNetworkAPI.hh>
#include <astra-sim/common/Logging.hh>
#include <astra-sim/system/Sys.hh>
#include <cxxopts/cxxopts.hpp>
#include <fstream>
#include <iostream>
#include <json/json.hpp>
#include <map>
#include <memory>
#include <queue>
#include <remote_memory_backend/analytical/AnalyticalRemoteMemory.hh>
#include <sstream>
#include <string>
#include <tuple>
#include <utility>
#include <vector>

namespace {

void fail(const std::string& why) {
    std::cerr << "margay: " << why << std::endl;
    std::exit(1);
}

/* the network as one rank sees it */
class Rank : public AstraSim::AstraNetworkAPI {
  public:
    Rank(margay* network, int rank, std::vector<Rank*>& ranks)
        : AstraNetworkAPI(rank), network(network), ranks(ranks) {}

    AstraSim::timespec_t sim_get_time() override {
        // whole nanoseconds, as its clock counts
        return {AstraSim::NS, static_cast<long double>(margay_now(network) / 1000)};
    }

    void sim_schedule(AstraSim::timespec_t delta, void (*then)(void*), void* argument) override {
        const auto ps = static_cast<uint64_t>(delta.time_val * 1000);
        if (margay_schedule(network, rank, ps, then, argument) != 0) {
            fail(margay_error(network));
        }
    }

    int sim_send(void*, uint64_t bytes, int, int to, int tag, AstraSim::sim_request*,
                 void (*sent)(void*), void* argument) override {
        const int64_t flow = margay_send(network, rank, to, bytes, sent, argument);
        if (flow < 0) {
            fail(margay_error(network));
        }
        ranks[to]->flows[{rank, flow}] = {tag, bytes};
        return 0;
    }

    int sim_recv(void*, uint64_t bytes, int, int from, int tag, AstraSim::sim_request*,
                 void (*received)(void*), void* argument) override {
        auto& channel = channels[{from, tag}];
        channel.expected.push({bytes, received, argument});
        channel.settle();
        return 0;
    }

    /* a flow has arrived */
    void arrived(int from, int64_t flow) {
        const auto found = flows.find({from, flow});
        const auto [tag, bytes] = found->second;
        flows.erase(found);
        auto& channel = channels[{from, tag}];
        channel.bytes += bytes;
        channel.settle();
    }

  private:
    struct Receive {
        uint64_t bytes;
        void (*received)(void*);
        void* argument;
    };

    /* what comes from one rank with one tag. a receive may ask for the bytes of several sends,
       and a send may answer several receives */
    struct Channel {
        uint64_t bytes = 0;
        std::queue<Receive> expected;

        void settle() {
            while (!expected.empty() && expected.front().bytes <= bytes) {
                const Receive next = expected.front();
                expected.pop();
                bytes -= next.bytes;
                // may come back here
                next.received(next.argument);
            }
        }
    };

    margay* network;
    std::vector<Rank*>& ranks;
    // by sender and flow: tag and bytes of what is on its way here
    std::map<std::pair<int, int64_t>, std::pair<int, uint64_t>> flows;
    // by sender and tag. an entry is never taken out, so a reference to it lasts
    std::map<std::pair<int, int>, Channel> channels;
};

void received(void* ranks, uint32_t host, uint32_t from, uint32_t flow) {
    (*static_cast<std::vector<Rank*>*>(ranks))[host]->arrived(from, flow);
}

std::string read(const std::string& path) {
    std::ifstream file(path);
    if (!file) {
        fail("cannot read " + path);
    }
    std::stringstream text;
    text << file.rdbuf();
    return text.str();
}

}  // namespace

int main(int argc, char* argv[]) {
    using cxxopts::value;
    cxxopts::Options options(argv[0], "ASTRA-sim on margay");
    options.add_options()
        ("workload-configuration", "execution traces, without .RANK.et", value<std::string>())
        ("system-configuration", "system", value<std::string>())
        ("network-configuration", "topology file", value<std::string>())
        ("logical-topology-configuration", "logical topology", value<std::string>())
        ("remote-memory-configuration", "remote memory", value<std::string>())
        ("comm-group-configuration", "communicator groups", value<std::string>()->default_value("empty"))
        ("logging-configuration", "logging", value<std::string>()->default_value("empty"))
        ("transport", "ue-1.1, rocev2, dcqcn, hpcc, timely or dctcp", value<std::string>()->default_value("ue-1.1"))
        ("seed", "of margay", value<uint64_t>()->default_value("1"))
        ("num-queues-per-dim", "queues per dimension", value<int>()->default_value("1"))
        ("comm-scale", "communication scale", value<double>()->default_value("1"))
        ("injection-scale", "injection scale", value<double>()->default_value("1"))
        ("rendezvous-protocol", "rendezvous", value<bool>()->default_value("false"));
    const auto given = options.parse(argc, argv);
    const auto text = [&](const char* name) {
        if (given.count(name) == 0 && !given[name].has_default()) {
            fail(std::string("--") + name + " is missing\n" + options.help());
        }
        return given[name].as<std::string>();
    };
    AstraSim::LoggerFactory::init(text("logging-configuration"));

    std::vector<int> dimensions;
    int ranks = 1;
    const auto logical = nlohmann::json::parse(read(text("logical-topology-configuration")));
    for (const auto& size : logical.at("logical-dims")) {
        dimensions.push_back(std::stoi(size.get<std::string>()));
        ranks *= dimensions.back();
    }
    margay* network = margay_new(read(text("network-configuration")).c_str(), text("transport").c_str(),
                                 given["seed"].as<uint64_t>());
    if (margay_error(network) != nullptr) {
        fail(margay_error(network));
    }
    if (margay_hosts(network) < static_cast<uint32_t>(ranks)) {
        fail("more ranks than hosts");
    }

    Analytical::AnalyticalRemoteMemory memory(text("remote-memory-configuration"));
    const std::vector<int> queues(dimensions.size(), given["num-queues-per-dim"].as<int>());
    std::vector<Rank*> interfaces;
    std::vector<std::unique_ptr<Rank>> own;
    std::vector<std::unique_ptr<AstraSim::Sys>> systems;
    for (int rank = 0; rank < ranks; rank++) {
        own.push_back(std::make_unique<Rank>(network, rank, interfaces));
        interfaces.push_back(own.back().get());
        systems.push_back(std::make_unique<AstraSim::Sys>(
            rank, text("workload-configuration"), text("comm-group-configuration"),
            text("system-configuration"), &memory, interfaces.back(), dimensions, queues,
            given["injection-scale"].as<double>(), given["comm-scale"].as<double>(),
            given["rendezvous-protocol"].as<bool>()));
    }
    margay_on_receive(network, received, &interfaces);
    for (auto& system : systems) {
        system->workload->fire();
    }
    if (margay_run(network) != 0) {
        fail(margay_error(network));
    }
    for (const auto& system : systems) {
        if (!system->workload->is_finished) {
            fail("rank " + std::to_string(system->id) + " has not finished, and nothing is left to happen");
        }
    }
    systems.clear();
    AstraSim::LoggerFactory::shutdown();
    margay_free(network);
    return 0;
}
