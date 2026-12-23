#!/usr/bin/env bash
# Run from an extracted GNU Desktop release. Never touch COSMOS_HOME or PATH.
set -euo pipefail
cd -- "$(dirname -- "$0")"
id=io.github.kenwaytis.Cosmos
prefix=$HOME/.local
share=${XDG_DATA_HOME:-$prefix/share}
if [[ ${1:-} == --system ]]; then
    prefix=/usr/local
    share=$prefix/share
    shift
fi
apps=$share/applications
theme=$share/icons/hicolor
bin=$prefix/lib/$id
entry=$apps/$id.desktop
legacy=$apps/cosmos-desktop.desktop
is_legacy() {
    [[ -f $1 && ! -L $1 ]] && cmp -s "$1" <(printf '%s\n' \
        '[Desktop Entry]' Name=Cosmos Type=Application Exec=/usr/local/bin/cosmos-desktop \
        Icon=application-x-executable 'Categories=Utility;')
}
sizes=(16 24 32 48 64 96 128 256 512 1024)
case ${1:-install} in
    install)
        if [[ -e $bin && ! -f $bin/.cosmos-install ]]; then
            echo "Refusing to overwrite unmanaged $bin" >&2
            exit 1
        fi
        [[ -x cosmos && -x cosmos-desktop && $bin == /* && $share == /* ]]
        install -d "$bin" "$apps"
        touch "$bin/.cosmos-install"
        for exe in cosmos cosmos-desktop; do
            install -m755 "$exe" "$bin/$exe.new"
            mv -fT "$bin/$exe.new" "$bin/$exe"
        done
        for n in "${sizes[@]}"; do
            src=assets/brand/$n.png
            if [[ $n == 512 ]]; then src=assets/cosmos.png; fi
            install -Dm644 "$src" "$theme/${n}x$n/apps/$id.png"
        done
        install -Dm644 assets/cosmos.svg "$theme/scalable/apps/$id.svg"
        # Desktop Entry string escaping is applied before Exec argument parsing.
        path=$(printf '%s' "$bin/cosmos-desktop" | sed 's/[\\"`$]/\\&/g; s/\\/\\\\/g; s/%/%%/g')
        while IFS= read -r line; do
            if [[ $line == Exec=* ]]; then printf 'Exec="%s"\n' "$path"; else printf '%s\n' "$line"; fi
        done < "$id.desktop" > "$entry"
        chmod 644 "$entry"
        # Only retire the exact legacy launcher, not custom commands or wrappers.
        if is_legacy "$legacy"; then
            mv -n "$legacy" "$legacy.bak"
        fi
        ;;
    uninstall)
        [[ -f $bin/.cosmos-install ]] || exit 0
        rm -f "$entry" "$theme/scalable/apps/$id.svg"
        for n in "${sizes[@]}"; do rm -f "$theme/${n}x$n/apps/$id.png"; done
        rm -f "$bin"/{cosmos,cosmos-desktop,.cosmos-install}
        rmdir --ignore-fail-on-non-empty "$bin"
        ;;
    *) echo 'Usage: bash install.sh [--system] [install|uninstall]' >&2; exit 2 ;;
esac
if command -v update-desktop-database >/dev/null; then update-desktop-database "$apps"; fi
if command -v gtk-update-icon-cache >/dev/null; then gtk-update-icon-cache -qtf "$theme"; fi
