# bash linux-server.sh <source.tar> <folder>: the server a release brings, built from the commit in the archive, and the answer the
# VPS updater asks of it. It leaves the program in the folder, and what built.ts reads of it.
#
# A program runs on no older glibc than the one it was built with, so this builds in Ubuntu 22.04, as the workflow on GitHub does:
# unpacked in a folder, where bubblewrap has it as the whole system without any rights. What the build knows of this computer are
# /build, /cargo and /rust, since a program carries the paths of what it was built from. Everything stays for the next time, in
# /var/tmp, and may be deleted.
set -euo pipefail
work=/var/tmp/beta-next-server
ubuntu=/var/tmp/agent-studio-ubuntu-22.04
archive=ubuntu-base-22.04.5-base-amd64.tar.gz
sum=242cd8898b33ea806ef5f13b1076ed7c76f9f989d18384452f7166692438ff1a
export PATH="$HOME/.cargo/bin:/usr/bin:/bin"
# One at a time, until its program is where it belongs.
exec 9>"$work.lock"
flock 9
rm -f "$2/built"
rm -rf "$work/source"
mkdir -p "$work/source" "$work/target" "$HOME/.cargo/registry"
# The commit and the files come from one archive, whatever its place holds by then.
cp "$1" "$work/source.tar"
commit=$(git get-tar-commit-id <"$work/source.tar")
# As new as they are here: Cargo builds again what is newer than its last build, and the archive has the time of the commit.
tar -xmf "$work/source.tar" -C "$work/source"
# The compiler the window has, whatever this computer's own is.
channel=$(sed -n 's/^channel = "\(.*\)"\r\?$/\1/p' "$work/source/native/rust-toolchain.toml")
rustup run "$channel" rustc --version 2>/dev/null || rustup toolchain install "$channel" --profile minimal
rust=$(rustup run "$channel" rustc --print sysroot)

inside() {
  local system=$1
  shift
  bwrap --die-with-parent --unshare-user --unshare-pid --uid 0 --gid 0 --clearenv \
    --bind "$system" / --dev /dev --proc /proc --tmpfs /tmp \
    --ro-bind "$(readlink -f /etc/resolv.conf)" /etc/resolv.conf \
    --bind "$work" /build --bind "$HOME/.cargo/registry" /cargo/registry --ro-bind "$rust" /rust \
    --setenv PATH /rust/bin:/usr/sbin:/usr/bin:/sbin:/bin --setenv HOME /tmp --setenv LC_ALL C.UTF-8 \
    --setenv CARGO_HOME /cargo --setenv CARGO_TARGET_DIR /build/target --chdir /build "$@"
}

# Whole or not at all: it gets its name once the compiler is in it.
if [ ! -d "$ubuntu" ]; then
  new=$(mktemp -d "$ubuntu.XXXXXX")
  trap 'rm -rf "$new"' EXIT
  curl -fsSL -o "$new.tar.gz" "https://cdimage.ubuntu.com/ubuntu-base/releases/22.04/release/$archive"
  echo "$sum  $new.tar.gz" | sha256sum -c - >/dev/null
  tar -xzf "$new.tar.gz" -C "$new" --no-same-owner --exclude='dev/*'
  rm "$new.tar.gz"
  # Its package manager gives up rights this has only one of.
  apt=(apt-get -qq -o APT::Sandbox::User=root -o Dpkg::Use-Pty=0)
  inside "$new" "${apt[@]}" update
  inside "$new" env DEBIAN_FRONTEND=noninteractive "${apt[@]}" install -y --no-install-recommends gcc libc6-dev >/dev/null
  chmod 755 "$new"
  mv "$new" "$ubuntu"
  trap - EXIT
fi

inside "$ubuntu" cargo build --manifest-path source/src-tauri/Cargo.toml --release --locked -p agent-studio-server -j 8 2>&1 |
  grep -E 'warning|error|Finished|agent-studio' | tail -20
built=$work/target/release/agent-studio-server
answer=$(inside "$ubuntu" target/release/agent-studio-server --server-check)
needs=$(objdump -T "$built" | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -1)
echo "$(stat -c %s "$built") bytes, answers $answer, needs $needs"
# As scripts/vps/update.ts asks for it.
grep -qx 'agent-studio-server 1' <<<"$answer" || { echo "That is no server the VPS takes."; exit 1; }
[ "$(printf '%s\n' GLIBC_2.35 "$needs" | sort -V | tail -1)" = GLIBC_2.35 ] || { echo "Ubuntu 22.04 has no $needs."; exit 1; }
if grep -qaF "$HOME/" "$built"; then
  echo "The program names $HOME, the folder of who builds it."
  exit 1
fi
mkdir -p "$2"
cp "$built" "$2/agent-studio-server"
{
  echo "$commit"
  cd "$2" && sha256sum agent-studio-server
} >"$2/built.new"
mv "$2/built.new" "$2/built"
echo "server of $commit"
