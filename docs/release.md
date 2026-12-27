# Releases

A release is one version of the `margay` crate on crates.io, and a GitHub release whose tag `v<version>` is on the commit the crate was packed from. CI makes it when a commit on `main` of `BTreeMap/Margay` passes and carries a version that crates.io does not have.

## Making a release

Raise `version` in `Cargo.toml` and in `Cargo.lock`. `cargo check` writes the second, and CI fails if the two differ. When CI passes for that commit on `main`, the run publishes the version and makes the GitHub release. Runs of `main` go one after another, so two runs cannot publish one version.

A published version is final. crates.io takes each version number once, and a yanked version keeps its number, so a mistake is fixed by the next version. With immutable releases on, GitHub locks the tag to its commit and signs an attestation of both, which `gh release verify` checks, by GitHub's documentation. A tag name that a release used cannot be used again.

## What each job may do

This table lists the jobs of `.github/workflows/ci.yml` and the permission each holds.

| Job | Permission | What it does |
| --- | --- | --- |
| `check` | Read the repository | Formats, lints, tests, builds the documentation, and builds the crate from its packed files |
| `proofs` | Read the repository | Runs Verus on the part of the kernel that is proved |
| `astra-sim` | Read the repository | Builds ASTRA-sim with margay and runs a collective. No other job waits for it |
| `publish` | Ask GitHub for an identity token | Trades the token at crates.io for a publish token, packs the commit and uploads it |
| `release` | Write repository contents | Makes the GitHub release, and with it the tag, at the run's commit |

The first three run code from elsewhere: Verus, ASTRA-sim, and tests. They hold no secret and cannot write.

`publish` and `release` run only for `main` of `BTreeMap/Margay`, after `check` and `proofs` passed. They compile nothing and run no test. `cargo publish --no-verify` packs the files of the commit that `check` built. `publish` uses one action, `rust-lang/crates-io-auth-action` from the crates.io team, pinned by commit, because GitHub gives the identity token to actions only. `release` uses `gh` as the runner has it.

The GitHub release has notes and no files. The crate is on crates.io, and it names its commit in `.cargo_vcs_info.json`.

## How crates.io knows the workflow

The repository stores no crates.io token. crates.io lists `BTreeMap/Margay` with `ci.yml` as a trusted publisher of the crate. In a run, GitHub signs an identity token that names the repository and the workflow file, crates.io ACKs it with a publish token for this crate, and the action revokes that token when the job ends.

crates.io checks the repository and the workflow file, not the branch. Whoever can push a branch to `BTreeMap/Margay` can therefore publish.

## Settings outside the workflow

- On crates.io, under the crate's settings, the trusted publisher is owner `BTreeMap`, repository `Margay`, workflow `ci.yml`, with no environment.
- On the same page, the option that requires trusted publishing makes crates.io refuse an upload made with an API token.
- On GitHub, immutable releases are turned on in the repository's settings and apply to releases made afterwards.
