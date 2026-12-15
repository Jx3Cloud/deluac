# Releasing deluac

The four packages share one version and one release tag. The `deluac-cli` package
installs the `deluac` executable. The previous `deluac` package has a separate release history.

## First workspace release

Choose an unused version and tag. Follow the preparation steps below through verification.
[crates.io requires an initial publication](https://crates.io/docs/trusted-publishing)
for each new package. Run `cargo publish --workspace --locked --dry-run` from the verified
commit and check all four archives. For the initial upload, use
`cargo publish --workspace --locked` locally with a credential authorized for new packages.
Skip step 4 for that version. Pushing its tag would try to publish it again.

Register the GitHub trusted publisher separately in the settings for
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
   builds every crate and checks its files and dependency checksums.
4. For subsequent releases, push the tag for the new, unpublished version from the verified commit.

```sh
version=$(cargo metadata --locked --no-deps --format-version 1 | jq -er '[.packages[].version] | unique | select(length == 1) | .[0]')
git tag -a "v$version" -m "deluac $version"
git push origin "refs/tags/v$version"
```

The tag must match the manifest version and point to a commit on `main`. The publish job
compares every crate's SHA-256 with the verified archives before requesting credentials.
If publication fails, check the versions on crates.io for all four packages first.
For a transient failure before any upload, rerun the failed job on the original tag.
If the source needs a fix, prepare a new version and tag.
