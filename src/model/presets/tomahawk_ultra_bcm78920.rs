#![doc = include_str!("tomahawk-ultra-bcm78920.md")]

use super::Source;
use crate::kernel::Duration;

/// the chip's page
pub const SOURCE: Source = Source {
    name: "tomahawk-ultra-bcm78920",
    title: "Broadcom Tomahawk Ultra, BCM78920 series",
    link: "https://www.broadcom.com/products/ethernet-connectivity/switching/strataxgs/bcm78920-series",
    notes: include_str!("tomahawk-ultra-bcm78920.md"),
};

/// first bit in to first bit out. for a switch that takes this, see `Network::cut_through`
pub const LATENCY: Duration = Duration::from_ns(250);
