#!/usr/bin/env bash
# Linux. Arguments: this checkout's cosmos, and the genuine v0.9.1 CLI.
set -euo pipefail
new=$(realpath "$1")
legacy=$(realpath "$2")
[[ $("$legacy" --version) == 'cosmos 0.9.1' ]]
version=$("$new" --version | cut -d' ' -f2)
base=$(mktemp -d)
trap 'rm -rf "$base"' EXIT
export HOME=$base
for order in old local race; do
    export COSMOS_HOME=$base/$order
    arch=$COSMOS_HOME/hosts/$(uname -m)
    old=$arch/v0.9.1-$(sha256sum "$legacy" | cut -d' ' -f1)/cosmos
    install -Dm700 "$legacy" "$old"
    chmod 700 "$COSMOS_HOME"
    cd "$COSMOS_HOME"
    bridge() { "$old" __managed-connect </dev/null | grep -qx ready; }
    snapshot() {
        echo '[4,{"op":"sync","id":"","after":0,"revision":0}]' | "$new" connect | python3 -c '
import json, sys
r = json.load(sys.stdin)
assert r["host_version"] == sys.argv[1], r["host_version"]
if sys.argv[1] != "0.9.1":
    assert {"protocol:4", "project-directories-v2", sys.argv[2]} <= set(r["capabilities"])' "$1" "$("$new" build-info | cut -d' ' -f2)"
    }
    case $order in
    old)
        bridge
        snapshot 0.9.1
        before=$(cat "$arch/active")
        id=$("$new" new)
        "$new" shell "$id" 'sleep 2; echo finished > proof'
        if "$new" update-host; then exit 1; fi
        [[ $(cat "$arch/active") == "$before" ]]
        "$new" watch "$id" >/dev/null
        grep -qx finished proof
        # A failed preflight must leave the live owner and its pin alone.
        candidate=$arch/v$version-$(sha256sum "$new" | cut -d' ' -f1)/cosmos
        printf damaged > "$candidate"
        if "$new" update-host; then exit 1; fi
        snapshot 0.9.1
        [[ $(cat "$arch/active") == "$before" ]]
        rm "$candidate"
        # Simulate failure to launch after the old owner has already exited.
        # The test-only sibling passes preflight but cannot serve.
        mkdir failed
        cp "$new" failed/caller
        cat >failed/cosmos <<'SH'
#!/bin/sh
[ "$1" = build-info ] || exit 1
exec "$(dirname "$0")/caller" build-info
SH
        chmod 700 failed/cosmos
        if failed/caller update-host 2>failure; then exit 1; fi
        grep -q 'previous Host restored' failure
        snapshot 0.9.1
        [[ $(cat "$arch/active") == "$before" ]]
        ;;
    local) "$new" ls; bridge; snapshot "$version" ;;
    race) bridge & pid=$!; "$new" ls; wait "$pid" ;;
    esac
    "$new" update-host
    snapshot "$version"
    [[ $(cat "$arch/active") == v"$version"-* ]]
    "$new" shutdown
    flock -w 10 daemon.lock true
    bridge
    snapshot "$version"
    "$new" shutdown
    flock -w 10 daemon.lock true
    echo "$order: OK"
done
