#!/usr/bin/env bash
# Linux CI only: exercise the packaged candidate without downloading a release,
# using the runner's own unprivileged UID and no existing SSH configuration.
set -euo pipefail
umask 077
[[ $(uname -sm) == 'Linux x86_64' && $EUID != 0 ]]
[[ $TARGET == x86_64-unknown-linux-musl ]]
base=$(mktemp -d "$HOME/cosmos-ssh.XXXXXXXX")
remote=$base/remote
sshd_pid=
cleanup() {
    local rc=$?
    trap - EXIT
    set +e
    if [[ $rc != 0 ]]; then
        tail -50 "$base/sshd.log" "$remote/daemon.log" 2>/dev/null
    fi
    if [[ -n $sshd_pid ]]; then
        kill "$sshd_pid" 2>/dev/null
        wait "$sshd_pid" 2>/dev/null
    fi
    # Only a failed test can leave a detached fixture writer behind.
    for pid in $(pgrep -u "$EUID" -x cosmos); do
        if [[ $(readlink "/proc/$pid/exe") == "$remote/hosts/"*/cosmos ]]; then
            kill "$pid" 2>/dev/null
        fi
    done
    rm -rf -- "$base"
    exit "$rc"
}
trap cleanup EXIT

# The workflow fetches this specific upstream v0.7.2 commit. Do not execute
# downloaded binaries or trust a movable tag. Cargo verifies Cargo.lock hashes.
legacy=ddcbf0b04743da2e764c19761c15ca622e80547a
[[ $(git rev-parse "$legacy^{tree}") == 41f3081d9ea9bc29e2dd36c83110df2370689418 ]]
mkdir "$base/src"
git archive "$legacy" | tar -xC "$base/src"
cargo build --locked --manifest-path "$base/src/Cargo.toml" --no-default-features \
    --bin cosmos --target "$TARGET" --target-dir "$base/build"
old=$base/build/$TARGET/debug/cosmos
[[ $("$old" __host-info) == 'cosmos 0.7.2 4' ]]
old_sha=$(sha256sum "$old" | cut -d' ' -f1)
export COSMOS_HOST_DIR=$base/packages COSMOS_LOOPBACK_ROOT=$base
candidate=$COSMOS_HOST_DIR/$TARGET/release/cosmos
install -Dm700 smoke/cosmos "$candidate"
version=$("$candidate" --version | cut -d' ' -f2)
sha=$(sha256sum "$candidate" | cut -d' ' -f1)
# Compile the harness once, reusing the candidate's release dependencies.
harness=$(cargo test --locked --release --target "$TARGET" --no-default-features \
    --test ssh_loopback --no-run --message-format=json | jq -ser \
    '.[] | select(.reason == "compiler-artifact" and .target.name == "ssh_loopback" and .executable != null) | .executable')
[[ -x $harness ]]

sshd=/usr/sbin/sshd
if [[ ! -x $sshd ]]; then
    # The runner has already refreshed the signed Ubuntu package indexes.
    # Extract the daemon privately, never install/start a system service.
    (cd "$base" && apt-get download openssh-server && dpkg-deb -x openssh-server_*.deb server)
    sshd=$base/server/usr/sbin/sshd
fi
mkdir "$base/home" "$base/work" "$base/client"
ssh-keygen -q -t ed25519 -N '' -f "$base/host_key"
ssh-keygen -q -t ed25519 -N '' -f "$base/client_key"
printf 'from="127.0.0.1",restrict %s\n' "$(cat "$base/client_key.pub")" > "$base/authorized_keys"
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
printf '[127.0.0.1]:%s %s\n' "$port" "$(cat "$base/host_key.pub")" > "$base/known_hosts"
cat > "$base/sshd.conf" <<EOF
ListenAddress 127.0.0.1:$port
PidFile $base/sshd.pid
HostKey $base/host_key
AuthorizedKeysFile $base/authorized_keys
AllowUsers $(id -un)
AuthenticationMethods publickey
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
PermitRootLogin no
PermitUserRC no
PermitTTY no
DisableForwarding yes
SetEnv COSMOS_HOME=$remote HOME=$base/home PATH=/usr/bin:/bin
EOF
cat > "$base/client.conf" <<EOF
Host 127.0.0.1
    Port $port
    User $(id -un)
    IdentityFile $base/client_key
    IdentitiesOnly yes
    IdentityAgent none
    BatchMode yes
    StrictHostKeyChecking yes
    GlobalKnownHostsFile /dev/null
    UserKnownHostsFile $base/known_hosts
    UpdateHostKeys no
EOF
unset SSH_AUTH_SOCK SSH_AGENT_PID
"$sshd" -D -e -f "$base/sshd.conf" > "$base/sshd.log" 2>&1 &
sshd_pid=$!
for _ in {1..100}; do
    kill -0 "$sshd_pid"
    [[ -s $base/sshd.pid ]] && break
    sleep .05
done
[[ $(ssh -F "$base/client.conf" 127.0.0.1 'printf %s "$COSMOS_HOME:$HOME"') == "$remote:$base/home" ]]

for scenario in idle busy; do
    echo "SSH v0.7.2 -> $version: $scenario"
    arch=$remote/hosts/x86_64
    install -Dm700 "$old" "$arch/v0.7.2-$old_sha/cosmos"
    chmod 700 "$remote"
    # The test submits shell jobs only. No model keys or external endpoints.
    cat > "$remote/config.toml" <<'EOF'
[[models]]
name = "offline"
id = "offline"
url = "http://127.0.0.1:1/v1/chat/completions"
EOF
    # First dial as a release client *before* staging. The legacy plain relay
    # must start and answer Sync rather than require an Internet download.
    python3 - "$base/client.conf" "$version" <<'PY'
import json, pathlib, shlex, subprocess, sys
script = pathlib.Path('src/transport/bootstrap.sh').read_text()
sync = json.dumps([4, dict(op='sync', id='', after=0, revision=0)])
proc = subprocess.run(['ssh', '-F', sys.argv[1], '127.0.0.1', '/bin/sh -c ' + shlex.quote(script)],
                      input=f'x86_64 {sys.argv[2]} 4 release relay\n{sync}\n',
                      stdout=subprocess.PIPE, text=True, check=True, timeout=30)
lines = proc.stdout.splitlines()
assert lines[:3] == ['cosmos-ssh-1', 'Linux x86_64', 'connect'], lines[:3]
assert json.loads(lines[3])['host_version'] == '0.7.2'
PY
    # COSMOS_HOST_DIR sends the packaged bytes over SSH through the verified
    # dev upload path. No test can silently substitute an upstream release.
    env -i PATH=/usr/bin:/bin HOME="$base/home" COSMOS_HOME="$base/client" \
        COSMOS_HOST_DIR="$COSMOS_HOST_DIR" COSMOS_LOOPBACK_ROOT="$base" COSMOS_LOOPBACK_CASE="$scenario" \
        timeout 150 "$harness" --ignored --exact ssh_legacy_cutover --nocapture
    flock -w 10 "$remote/daemon.lock" true
    [[ $(cat "$arch/active") == "dev-$version-$sha" ]]
    cmp "$candidate" "$arch/dev-$version-$sha/cosmos"
    if [[ $scenario == busy ]]; then
        printf 'resumed\n' | cmp - "$base/work/drain-proof"
    fi
    mv "$remote" "$base/finished-$scenario"
done
