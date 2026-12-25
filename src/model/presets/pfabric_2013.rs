#![doc = include_str!("pfabric-2013.md")]

use super::Source;

/// the paper
pub const SOURCE: Source = Source {
    name: "pfabric-2013",
    title: "Alizadeh et al., pFabric: Minimal Near-Optimal Datacenter Transport, SIGCOMM 2013",
    link: "https://people.csail.mit.edu/alizadeh/papers/pfabric-sigcomm13.pdf",
    notes: include_str!("pfabric-2013.md"),
};

/// leaves, spines, and hosts at a leaf: the shape `LeafSpine::new` takes
pub const SHAPE: (u32, u32, u32) = (9, 4, 16);

/// Gb/s of a line to a host, and of one between a leaf and a spine
pub const SPEEDS: (u64, u64) = (10, 40);
