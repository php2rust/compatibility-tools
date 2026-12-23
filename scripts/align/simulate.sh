#!/usr/bin/env bash
# Tests `branch = "main"` for all php2rust repositories without a merge.
#
#   scripts/align/simulate.sh WORKDIR        prepare copies, resolve app and repos
#   scripts/align/simulate.sh WORKDIR check  then also `cargo check` the app
#
# It clones each repository, rewrites the copy with align.py, publishes it as a
# one-commit local remote, and points Cargo at these remotes with git's
# `insteadOf`. Nothing is pushed to GitHub. Needs git, gh, python3, cargo.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$1"; W=$(cd "$1" && pwd); export W here
mkdir -p "$W"/{mirrors,work,sim,log}
python=$(command -v python3 || command -v python); export python

prepare() {
    r=$1
    [ -d "$W/mirrors/$r.git" ] || git clone -q --bare --single-branch -b main \
        "https://github.com/php2rust/$r.git" "$W/mirrors/$r.git"
    rm -rf "$W/work/$r" "$W/sim/$r.git"
    git -c core.longpaths=true clone -q "$W/mirrors/$r.git" "$W/work/$r"
    "$python" "$here/align.py" "$W/work/$r" "$r" > "$W/log/$r.align"
    cd "$W/work/$r"; git add -A
    c=$(git -c user.name=t -c user.email=t@example.com commit-tree "$(git write-tree)" -m sim)
    git init -q --bare -b main "$W/sim/$r.git"
    git push -qf "$W/sim/$r.git" "$c:refs/heads/main"
}
duplicates() {
    awk '/^name/{n=$3} /^source.*php2rust/{print n}' Cargo.lock | sort | uniq -d | tr '\n' ' '
}
resolve() {
    r=$1; cd "$W/work/$r"; [ -f Cargo.toml ] || return 0
    # Unlock the crates whose old locked versions conflict between the ports.
    pk=$(awk -F'"' '/^name = "(socket2|icu_[a-z_]*)"/{n=$2} /^version/&&n{print n"@"$2; n=""}' Cargo.lock)
    if [ -n "$pk" ]; then args=$pk; else args=--workspace; fi
    e=0; cargo update $args > "$W/log/$r.lock" 2>&1 || e=$?
    echo "$r exit=$e duplicates=[$(duplicates)] old_revs=$(grep -cE 'php2rust/[^"]*\?rev=' Cargo.lock || true)"
}
export -f prepare duplicates resolve

gh repo list php2rust --limit 200 --json name,isArchived,isPrivate,defaultBranchRef \
    --jq '.[]|select((.isArchived|not) and (.isPrivate|not) and .defaultBranchRef.name=="main")|.name' \
    | grep -v '^\.github$' > "$W/repos.txt"
xargs -P 8 -I{} bash -c 'prepare {}' < "$W/repos.txt"

export CARGO_NET_GIT_FETCH_WITH_CLI=true GIT_CONFIG_COUNT=1
if command -v cygpath > /dev/null; then url=file:///$(cygpath -m "$W/sim"); else url=file://$W/sim; fi
export GIT_CONFIG_KEY_0="url.$url/.insteadOf" GIT_CONFIG_VALUE_0="https://github.com/php2rust/"
# A separate CARGO_HOME: the stand-in commits must not enter the real git cache.
export CARGO_HOME="$W/cargo-home"
rm -rf "$W/app"; cp -r "$here/app" "$W/app"
(cd "$W/app" && cargo generate-lockfile > "$W/log/app.lock" 2>&1 && echo "app duplicates=[$(duplicates)]")
xargs -P 6 -I{} bash -c 'resolve {}' < "$W/repos.txt"
if [ "${2:-}" = check ]; then (cd "$W/app" && cargo check); fi
