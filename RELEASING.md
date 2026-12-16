# Releasing deluac

The five packages share one version. The `deluac` package provides the Rust SDK.
The `deluac-cli` package installs the `deluac` executable.

## Trusted publishing

The first workspace release, 0.5.0, uses separate uploads for the four new
packages and the SDK under its existing name. Leave that version untagged to
avoid publishing it again. Use one release tag for subsequent releases.

Check the GitHub trusted publisher separately in the settings for
[`deluac`](https://crates.io/crates/deluac/settings),
[`deluac-core`](https://crates.io/crates/deluac-core/settings),
[`deluac-decompiler`](https://crates.io/crates/deluac-decompiler/settings),
[`deluac-vm`](https://crates.io/crates/deluac-vm/settings) and
[`deluac-cli`](https://crates.io/crates/deluac-cli/settings).
Use owner `Jx3Cloud`, repository `deluac`, workflow filename `publish.yml` and environment `crates-io`.
On GitHub, restrict that environment to tags matching `v*`. Only repository administrators
can create these tags, and the repository rules block updates and deletions.

[The workflow](.github/workflows/publish.yml) uses OIDC to request a short-lived token.
Keep long-lived tokens out of GitHub. Enable **Trusted Publishing Only** on crates.io
after confirming the first successful OIDC release.

## Prepare a release

1. Set `workspace.package.version` and the exact sibling versions in `workspace.dependencies`
   in the root `Cargo.toml`. Refresh `Cargo.lock` with `cargo check --workspace` and update the release notes.
2. Run the [regression corpora](README.md#regression-corpus) locally with all supported compilers.
   Keep private inputs and reports local. Review the release changes and land the commit on `main`.
3. Run `gh workflow run publish.yml --ref main` and check the result in Actions.
   Manual runs only verify. The workflow tests the default and a reduced feature set,
   runs the TypeScript bindings against the SDK in Bun and Node, builds every crate
   and checks its files and dependency checksums. The release tag publishes only
   the five Cargo packages.
4. For subsequent releases, push the tag for the new, unpublished version from the verified commit.

```sh
version=$(cargo metadata --locked --no-deps --format-version 1 | jq -er '[.packages[].version] | unique | select(length == 1) | .[0]')
git tag -a "v$version" -m "deluac $version"
git push origin "refs/tags/v$version"
```

The tag must match the manifest version and point to a commit on `main`. The publish job
compares every crate's SHA-256 with the verified archives before requesting credentials.
If publication fails, check the versions on crates.io for all five packages first.
For a transient failure before any upload, rerun the failed job on the original tag.
If the source needs a fix, prepare a new version and tag.
