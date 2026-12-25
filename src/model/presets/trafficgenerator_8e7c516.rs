#![doc = include_str!("trafficgenerator-8e7c516.md")]

use super::Source;
use crate::model::workload::FlowSizeCdf;

/// the repository
pub const SOURCE: Source = Source {
    name: "trafficgenerator-8e7c516",
    title: "HKUST-SING TrafficGenerator, conf",
    link: "https://github.com/HKUST-SING/TrafficGenerator",
    notes: include_str!("trafficgenerator-8e7c516.md"),
};

/// flow sizes of a data mining cluster, as the VL2 paper measured it
pub const DATA_MINING: FlowSizeCdf<'static> = FlowSizeCdf::read(&[
    (0, 0),
    (180, 1_000),
    (216, 2_000),
    (560, 3_000),
    (900, 4_000),
    (1_100, 5_000),
    (1_870, 6_000),
    (3_160, 7_000),
    (10_000, 8_000),
    (400_000, 9_000),
    (3_160_000, 9_500),
    (100_000_000, 9_800),
    (1_000_000_000, 10_000),
]);
