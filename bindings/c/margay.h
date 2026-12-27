/* margay for programs in C and C++: a network whose hosts the program drives, by calls.
   one thread. SPDX-License-Identifier: MIT */
#ifndef MARGAY_H
#define MARGAY_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct margay margay;

/* `topology`: the text of a topology file as the ns-3 of ASTRA-sim and of the HPCC authors
   reads it. `transport`: ue-1.1 (Ultra Ethernet with NSCC and trimming), or RoCEv2 with PFC
   and dcqcn, hpcc, timely or dctcp, or rocev2 without congestion control. never null: ask
   margay_error whether it could be built */
margay *margay_new(const char *topology, const char *transport, uint64_t seed);
void margay_free(margay *);

/* why the last function that failed did, until the next that fails. null if none has */
const char *margay_error(const margay *);

/* hosts are numbered from 0 by their place in the topology, without the switches */
uint32_t margay_hosts(const margay *);

/* in picoseconds */
uint64_t margay_now(const margay *);

/* `received` is called at `host` when flow `flow` of host `from` has arrived in full */
void margay_on_receive(margay *,
                       void (*received)(void *context, uint32_t host, uint32_t from, uint32_t flow),
                       void *context);

/* the two below act now, before a run or in a call from one. in a call they act for the host it
   is made at, and for no other: a host cannot reach another in no time */

/* starts a flow of `bytes`, at least 1. returns its number at `src`, from 0 on, or -1. `sent` is
   called at `src` once the last byte is acknowledged */
int64_t margay_send(margay *, uint32_t src, uint32_t dst, uint64_t bytes,
                    void (*sent)(void *context), void *context);

/* `then` is called at `host` after `ps`. returns 0, or -1 */
int margay_schedule(margay *, uint32_t host, uint64_t ps, void (*then)(void *context),
                    void *context);

/* runs until nothing is left to happen. returns 0, or -1, as when flows are left that will never
   be acknowledged, which a deadlock of PFC does */
int margay_run(margay *);

#ifdef __cplusplus
}
#endif

#endif
