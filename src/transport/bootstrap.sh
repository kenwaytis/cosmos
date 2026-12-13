# Executed by /bin/sh -c. Stdin is the upload and then the NDJSON stream;
# never source login files or evaluate input. Each write waits for an ack.
set -eu
old_mask=$(umask)
umask 077
echo cosmos-ssh-1
echo "$(uname -s) $(uname -m)"
read -r arch version protocol source
profile=${COSMOS_HOME:-"$HOME/.cosmos"}
root=$profile/hosts/$arch
info="cosmos $version $protocol"
probe() {
    [ -x "$1" ] && [ "$("$1" __host-info </dev/null 2>/dev/null)" = "$info" ]
}
start() {
    echo "$2"
    umask "$old_mask"
    exec "$1" "$2"
}
# Leave user installations alone. An explicit hosts.binary bypasses this script.
if [ "$source" = release ]; then
    for bin in "$HOME/.local/bin/cosmos" "$HOME/.cargo/bin/cosmos" "$(command -v cosmos || :)"; do
        if probe "$bin"; then start "$bin" connect; fi
    done
    prefix=v$version
else
    prefix=dev-$version
fi
# Apply the same private-profile invariant as init() before reading managed code.
mkdir -p "$profile"
[ "$(stat -Lc %u:%a "$profile")" = "$(id -u):700" ] || { echo private; exit 1; }
command -v sha256sum >/dev/null || { echo no-sha256; exit 1; }
checksum() {
    line=$(sha256sum < "$1") || return 1
    [ "${line%% *}" = "$2" ]
}
for dir in "$root/$prefix-"*; do
    bin=$dir/cosmos
    [ -f "$bin" ] || continue
    digest=${dir##*-}
    [ "$dir" = "$root/$prefix-$digest" ] || continue
    [ "$source" = release ] || [ "$source" = "$digest" ] || continue
    if checksum "$bin" "$digest" && probe "$bin"; then start "$bin" __managed-connect; fi
done

echo need
read -r size digest
dir=$root/$prefix-$digest
mkdir -p "$dir"
tmp=$(mktemp "$dir/.upload.XXXXXXXX")
trap 'rm -f "$tmp"' EXIT
trap 'exit 1' HUP INT TERM
echo upload
head -c "$size" > "$tmp"
checksum "$tmp" "$digest" || { echo corrupt; exit 1; }
chmod 700 "$tmp"
probe "$tmp" || { echo incompatible; exit 1; }
# Same filesystem, same digest for concurrent writers. No active executable
# is truncated; even a lost connection after rename leaves a reusable host.
mv -fT "$tmp" "$dir/cosmos"
trap - EXIT HUP INT TERM
start "$dir/cosmos" __managed-connect
