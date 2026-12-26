/* host 0 asks host 1 for 1 MB and says when it has it. SPDX-License-Identifier: MIT
     cargo build --release
     cc example.c target/release/libmargay_c.a -lpthread -ldl -lm -o example && ./example */
#include "margay.h"

#include <stdio.h>

/* three nodes, one of them a switch, and two cables. then the switches, and a cable a line */
static const char *topology = "3 1 2\n"
                              "2\n"
                              "0 2 400Gbps 500ns 0\n"
                              "1 2 400Gbps 500ns 0\n";

static void sent(void *context) {
    (void)context;
}

static void received(void *context, uint32_t host, uint32_t from, uint32_t flow) {
    margay *network = context;
    (void)flow;
    if (host == 1) {
        margay_send(network, host, from, 1000000, sent, NULL);
    } else {
        printf("answer after %.3f us\n", margay_now(network) / 1e6);
    }
}

int main(void) {
    margay *network = margay_new(topology, "ue-1.1", 1);
    if (margay_error(network) != NULL) {
        fprintf(stderr, "%s\n", margay_error(network));
        return 1;
    }
    margay_on_receive(network, received, network);
    margay_send(network, 0, 1, 100, sent, NULL);
    if (margay_run(network) != 0) {
        fprintf(stderr, "%s\n", margay_error(network));
        return 1;
    }
    margay_free(network);
    return 0;
}
