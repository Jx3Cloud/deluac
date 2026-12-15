# Releasing deluac

## Configure Trusted Publishing once

In [deluac settings](https://crates.io/crates/deluac/settings), add a GitHub trusted publisher
with owner `Jx3Cloud`, repository `deluac`, workflow filename `publish.yml` and environment `crates-io`.
On GitHub, restrict that environment to tags matching `v*`. Only repository administrators
can create these tags, and the repository rules block updates and deletions.

[The workflow](.github/workflows/publish.yml) uses OIDC to request a short-lived token.
Keep long-lived tokens out of GitHub. Enable **Trusted Publishing Only** on crates.io
after confirming the first successful OIDC release.

## Prepare and publish

1. Update the version in `Cargo.toml` and `Cargo.lock` and the release notes in `README.md`.
2. Run the [regression corpora](README.md#regression-corpus) locally with all supported compilers.
   Keep private inputs and reports local. Review the release changes and land the commit on `main`.
3. Run `gh workflow run publish.yml --ref main` and check the result in Actions.
   Manual runs only verify. The workflow tests the default and a reduced feature set,
   builds the crate and checks its files against the checkout.
4. From the verified commit, push the version tag to authorize publication.

```sh
version=$(cargo metadata --locked --no-deps --format-version 1 | jq -er '.packages[] | select(.name == "deluac") | .version')
git tag -a "v$version" -m "deluac $version"
git push origin "refs/tags/v$version"
```

The tag must match the manifest version and point to a commit on `main`. The publish job
compares the crate's SHA-256 with the verified archive before requesting credentials.
If publication fails, check [crates.io](https://crates.io/crates/deluac/versions) first.
For a transient failure before upload, rerun the failed job on the original tag.
If the source needs a fix, prepare a new version and tag.
