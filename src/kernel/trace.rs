//! where records go. handlers write, nothing reads back

use super::node::NodeId;
use super::time::Time;

/// receives the trace of a run
pub trait Sink<R> {
    /// false: handlers skip building records
    fn keeps(&self) -> bool {
        true
    }

    /// one record, from the handler of `node` at `time`
    fn record(&mut self, time: Time, node: NodeId, record: R);
}

/// keeps nothing
impl<R> Sink<R> for () {
    fn keeps(&self) -> bool {
        false
    }

    fn record(&mut self, _: Time, _: NodeId, _: R) {}
}

/// keeps everything, in the order given
impl<R> Sink<R> for Vec<(Time, NodeId, R)> {
    fn record(&mut self, time: Time, node: NodeId, record: R) {
        self.push((time, node, record));
    }
}
