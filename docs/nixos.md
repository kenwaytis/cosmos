# Cosmos on NixOS

## Windows client → NixOS Host

Use the normal [SSH setup](../README.md#ssh). On Windows, first check `ssh -T -oBatchMode=yes devbox echo ok` against a trusted OpenSSH alias. Verify the server fingerprint independently and arrange key login before using Cosmos. Do not disable host key checking. In **Settings → Hosts & connections** add `devbox` and leave **binary** unset. No Nix evaluation, sudo, `nix-ld`, compiler or GitHub access is needed on the server.

- Supported targets: Linux `x86_64` and `aarch64` (also reported as `amd64` and `arm64`). The client selects its own version of `cosmos-linux-<arch>-musl.tar.gz`, verifies the archive and streams the CLI/Host, not the GNU Desktop. For an unpublished client see [development builds](../README.md#ssh) and `COSMOS_HOST_DIR`.
- Requires a silent non-interactive SSH shell that accepts the probe and `/bin/sh -c`, standard NixOS `/bin/sh`, GNU coreutils and a writable, executable, private profile (`COSMOS_HOME`, default `~/.cosmos`, owner only, mode `0700`). A `noexec` home cannot run a managed Host. Remote `COSMOS_HOME` must be set **on the server**; setting it in PowerShell only isolates the client.
- If `uname` isn't on PATH the probe tries `/run/current-system/sw/bin/uname`. On NixOS the bootstrap appends system and user profile bins without replacing existing PATH entries. No login files are sourced. The daemon inherits this environment on **startup**; reconnecting does not refresh an existing daemon. Shell jobs use `/bin/sh`, not an interactive shell, `direnv` or `nix develop` automatically.

With a trusted remote project directory and a configured Host named `build`, test without calling a model:

```powershell
cosmos -H build ls
cosmos -H build new /absolute/remote/project
cosmos -H build shell SESSION_ID 'uname -sm; command -v nix'
cosmos -H build watch SESSION_ID
cosmos -H build remote --json
```

Replace `SESSION_ID` with the printed ID. Reopen the session after reconnecting. `ls` requires the protocol handshake, not just successful SSH. Back up the profile and drain work before requesting `cosmos -H build remote --update`; inspect the returned pending/managed status. A matching preinstalled CLI can be reused. A manual `hosts.binary` bypasses the bootstrap (including PATH setup); Nix-managed installations must be updated through Nix, not by the remote manager.

## Local CLI and Desktop

For just the CLI, the [static musl archive](../README.md#cosmos) for the machine architecture works without an FHS loader. Verify `SHA256SUMS` before extraction. The generic GNU desktop archive may fail with “No such file or directory” even when present because its ELF interpreter isn't installed. Instead, from a source checkout with recent nixpkgs on `NIX_PATH` and a Rust toolchain in nixpkgs new enough for `Cargo.lock`:

```sh
nix-build ./default.nix --arg desktop false -o result-cli
result-cli/bin/cosmos --version
nix-build ./default.nix -o result-desktop
result-desktop/bin/cosmos-desktop
```

For a declarative install add `(import /path/to/cosmos { inherit pkgs; })` to `environment.systemPackages` or `home.packages`; use `desktop = false;` inside the argument set for headless only. The CLI uses the caller's Rust toolchain. Desktop needs Rust 1.100 or newer for `std::mem::DropGuard` in `gpui-pre`. With an older default compiler the package selects `rustPackages_1_100` from the caller's nixpkgs if available; otherwise it fetches a hash-pinned [NixOS snapshot](https://releases.nixos.org/nixos/unstable/nixos-27.05pre1143173.0e38b80e8995/nixexprs.tar.xz) for Rust and Cargo only. This fallback requires network access on first use but does not change system channels. Both native builds use the Nix store loader, not the static cross-build. Keep the CLI and Desktop together. Upgrade by rebuilding the package, not by replacing files in the immutable store.

Desktop additionally needs a graphical session (Wayland or X11), working graphics drivers/Vulkan and fonts. ARM64 Desktop is a source-build target, not a published or hardware-validated desktop package. Install OpenSSH for outgoing connections and project tools such as Git separately. Use Nix-packaged agents or absolute executable paths if a third-party binary expects a foreign loader or a script requires an absent interpreter. The static Host does not fix child binaries or shebangs.

## Verification boundaries

`cargo test --locked --no-default-features --test bootstrap nixos_without_login_path` on Linux exercises a synthetic system profile with an empty PATH, interrupted uploads, digest rejection, repair, Sync and management probes. The Nix build runs this test too. Linux release CI checks both musl ELFs for a loader and shared dependencies; the separate x86-64 loopback test covers busy/idle legacy upgrades. These checks do not substitute for a real NixOS SSH server, a Nix sandbox build or a graphical session.
