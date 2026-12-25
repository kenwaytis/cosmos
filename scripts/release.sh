#!/usr/bin/env bash
# Called by CI after Cargo, package versions and all six assets are checked.
set -euo pipefail
version=$1
tag="v$version"
if [[ ${GITHUB_REF_TYPE:-} == tag && ${GITHUB_REF_NAME:-} != "$tag" ]]; then
    echo "Tag does not match Cargo version $version" >&2
    exit 1
fi

# Keep the stable acceptance gate. A candidate is never promoted to Latest.
flags=(--draft)
# Publish this approved stable tag only after CI verifies all assets.
if [[ $tag == v0.11.10 ]]; then flags=(--latest); fi
title="Cosmos $tag"
if [[ $version == *-* ]]; then
    flags=(--prerelease --latest=false)
    if [[ $version =~ ^([0-9]+\.[0-9]+\.[0-9]+)-(alpha|beta|rc)\.([0-9]+)$ ]]; then
        title="Cosmos v${BASH_REMATCH[1]} ${BASH_REMATCH[2]^^}${BASH_REMATCH[3]}"
    fi
fi
heading=$(head -n 1 RELEASE.md)
if [[ $heading == '# '* ]]; then title+=" — ${heading:2}"; fi
printf '%s: %s (%s)\n' "$tag" "$title" "${flags[*]}"
if [[ $2 == --check ]]; then exit 0; fi
[[ $2 == --publish && $GITHUB_REF_TYPE == tag && $GITHUB_REF_NAME == "$tag" ]]
(cd release && sha256sum -c SHA256SUMS)
gh release create "$tag" --verify-tag "${flags[@]}" --title "$title" --notes-file RELEASE.md \
    release/cosmos-windows-x64{.zip,-setup.exe} release/cosmos-linux-{x86_64,aarch64}-musl.tar.gz release/cosmos-linux-x86_64-gnu.tar.gz \
    release/cosmos-macos-arm64.tar.gz release/SHA256SUMS
