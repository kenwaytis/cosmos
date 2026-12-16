# Executed by /bin/sh -c. Stdin is the upload and then the NDJSON stream;
# never source login files or evaluate input. Each write waits for an ack.
set -eu
# sshd need not load NixOS profiles. Preserve existing tool precedence, avoid
# adding an empty PATH element, and pass the same PATH to the daemon and jobs.
if [ -x "/run/current-system/sw/bin/uname" ]; then
    PATH=${PATH:+"$PATH:"}"/run/current-system/sw/bin"
    case ${HOME:-} in
        /*) PATH=$PATH:$HOME/.nix-profile/bin:$HOME/.local/state/nix/profile/bin ;;
    esac
    # Home Manager with useUserPackages installs here rather than ~/.nix-profile.
    if [ -d /etc/profiles/per-user ]; then
        PATH=$PATH:/etc/profiles/per-user/$(id -un)/bin
    fi
    export PATH
fi
old_mask=$(umask)
umask 077
echo cosmos-ssh-1
echo "$(uname -s) $(uname -m)"
read -r arch version protocol source mode
case "$arch" in x86_64|aarch64) ;; *) exit 1 ;; esac
case "$version" in ''|*[!0-9A-Za-z.+-]*) exit 1 ;; esac
case "$protocol" in ''|*[!0-9]*) exit 1 ;; esac
case "$source" in release) ;; ''|*[!0-9a-f]*) exit 1 ;; *) [ "${#source}" = 64 ] || exit 1 ;; esac
case "$mode" in ''|relay|probe|apply) ;; *) exit 1 ;; esac
profile=${COSMOS_HOME:-"$HOME/.cosmos"}
root=$profile/hosts/$arch
info="cosmos $version $protocol"
probe() {
    [ -x "$1" ] && [ "$("$1" __host-info </dev/null 2>/dev/null)" = "$info" ]
}
start() {
    echo "$2"
    umask "$old_mask"
    case "$mode" in
        probe) exec "$1" __host-manager ;;
        apply) exec "$1" __host-manager --update ;;
        *) exec "$1" "$2" ;;
    esac
}
# Leave user installations alone. An explicit hosts.binary bypasses this script.
if [ "$source" = release ]; then
    for bin in "$HOME/.local/bin/cosmos" "$HOME/.cargo/bin/cosmos" "$(command -v cosmos || :)"; do
        if [ "${mode:-relay}" = relay ] && probe "$bin"; then start "$bin" connect; fi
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
for base in "$profile/hosts" "$root"; do
    [ ! -L "$base" ] || { echo private; exit 1; }
done
for dir in "$root/$prefix-"*; do
    [ ! -L "$dir" ] && [ ! -L "$dir/cosmos" ] || { echo private; exit 1; }
    bin=$dir/cosmos
    [ -f "$bin" ] || continue
    digest=${dir##*-}
    [ "${#digest}" = 64 ] || continue
    [ "$dir" = "$root/$prefix-$digest" ] || continue
    [ "$source" = release ] || [ "$source" = "$digest" ] || continue
    if checksum "$bin" "$digest" && probe "$bin"; then start "$bin" __managed-connect; fi
done

# A legacy data relay never gets __managed-connect (that would request
# Shutdown). Reuse it while the independent manager stages a new release.
if [ "$mode" = relay ] && [ "$source" = release ] && [ ! -e "$root/active" ]; then
    for old in 0.8.0 0.7.3 0.7.2; do
        for dir in "$root/v$old-"*; do
            bin=$dir/cosmos
            digest=${dir##*-}
            [ "${#digest}" = 64 ] && [ "$dir" = "$root/v$old-$digest" ] || continue
            [ -f "$bin" ] && [ ! -L "$dir" ] && [ ! -L "$bin" ] || continue
            if checksum "$bin" "$digest" && [ "$("$bin" __host-info </dev/null 2>/dev/null)" = "cosmos $old $protocol" ]; then start "$bin" connect; fi
        done
    done
fi
echo need
read -r size digest
case "$size" in ''|*[!0-9]*) exit 1 ;; esac
case "$digest" in ''|*[!0-9a-f]*) exit 1 ;; esac
[ "$size" -gt 0 ] && [ "$size" -le 134217728 ] && [ "${#digest}" = 64 ] || exit 1
[ "$source" = release ] || [ "$source" = "$digest" ] || exit 1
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
