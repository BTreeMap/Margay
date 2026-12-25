#![doc = include_str!("hpcc-2019.md")]

use super::Source;
use crate::model::workload::FlowSizeCdf;

/// the repository of the paper's authors
pub const SOURCE: Source = Source {
    name: "hpcc-2019",
    title: "Li et al., HPCC: High Precision Congestion Control, SIGCOMM 2019: the traffic generator of its repository",
    link: "https://github.com/alibaba-edu/High-Precision-Congestion-Control",
    notes: include_str!("hpcc-2019.md"),
};

/// flow sizes of a web search cluster, as the DCTCP paper measured it
pub const WEB_SEARCH: FlowSizeCdf<'static> = FlowSizeCdf::read(&[
    (0, 0),
    (10_000, 1_500),
    (20_000, 2_000),
    (30_000, 3_000),
    (50_000, 4_000),
    (80_000, 5_300),
    (200_000, 6_000),
    (1_000_000, 7_000),
    (2_000_000, 8_000),
    (5_000_000, 9_000),
    (10_000_000, 9_700),
    (30_000_000, 10_000),
]);

/// flow sizes of a Hadoop cluster at Facebook
pub const HADOOP: FlowSizeCdf<'static> = FlowSizeCdf::read(&[
    (0, 0),
    (100, 100),
    (200, 200),
    (300, 500),
    (350, 1_500),
    (400, 2_000),
    (500, 3_000),
    (600, 4_000),
    (700, 5_000),
    (1_000, 6_000),
    (2_000, 6_700),
    (7_000, 7_000),
    (30_000, 7_200),
    (50_000, 8_200),
    (80_000, 8_700),
    (120_000, 9_000),
    (300_000, 9_500),
    (1_000_000, 9_750),
    (2_000_000, 9_900),
    (10_000_000, 10_000),
]);
