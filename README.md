# margay

A packet-level network simulator, planned around a formally verified core.

This version is documentation only. The design is in [docs/design.md](https://github.com/BTreeMap/Margay/blob/main/docs/design.md), and there is no simulator to run yet.

## Goals

- The same input and seed give the same result, on one thread or many.
- Proofs cover the Rust code that runs. The first targets are event order, causality (no event affects an earlier one) and packet conservation (every packet sent is delivered, dropped or still in flight).
- Each network model states what it simplifies.
- Speed is a design requirement from the start, measured against ns-3 and htsim on the same workloads.

## What a proof can show

A proof can show that the code follows its model. It cannot show that the model matches a real network, so models also need checking against measurements.

## License

MIT
