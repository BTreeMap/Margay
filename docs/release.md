# Releases

A release is one version of the `margay` crate on crates.io, and the tag `v<version>` on the commit it was packed from. CI makes it when a commit on `main` of `BTreeMap/Margay` passes and carries a version that crates.io does not have.

## Making a release

Raise `version` in `Cargo.toml` and in `Cargo.lock`. `cargo check` writes the second, and CI fails if the two differ. When CI passes for that commit on `main`, the run publishes the version and tags the commit. Runs of `main` go one after another, so two runs cannot publish one version.

A published version is final. crates.io takes each version number once, and a yanked version keeps its number, so a mistake is fixed by the next version.

## What each job may do

This table lists the three jobs of `.github/workflows/ci.yml` and the permission each holds.

| Job | Permission | What it does |
| --- | --- | --- |
| `check` | Read the repository | Formats, lints, tests, builds the documentation, and builds the crate from its packed files |
| `publish` | Ask GitHub for an identity token | Trades the token at crates.io for a publish token, packs the commit and uploads it |
| `tag` | Write repository contents | Makes the tag at the run's commit |

`check` runs code from elsewhere: build scripts and macros of dependencies, and tests. It holds no secret and cannot write.

`publish` and `tag` run only for `main` of `BTreeMap/Margay`, after `check` passed. They compile nothing and run no test. `cargo publish --no-verify` packs the files of the commit that `check` built. `publish` uses one action, `rust-lang/crates-io-auth-action` from the crates.io team, pinned by commit, because GitHub gives the identity token to actions only. `tag` uses `gh` as the runner has it.

## How crates.io knows the workflow

The repository stores no crates.io token. crates.io lists `BTreeMap/Margay` with `ci.yml` as a trusted publisher of the crate. In a run, GitHub signs an identity token that names the repository and the workflow file, crates.io answers it with a publish token for this crate, and the action revokes that token when the job ends.

crates.io checks the repository and the workflow file, not the branch. Whoever can push a branch to `BTreeMap/Margay` can therefore publish.

Two settings are outside the workflow, on crates.io under the crate's settings. The trusted publisher is owner `BTreeMap`, repository `Margay`, workflow `ci.yml`, with no environment. The option that requires trusted publishing makes crates.io refuse an upload made with an API token.
