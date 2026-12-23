#!/bin/bash
# Clones $DRAY_REPO to ~/dray/<name>, or brings the clone a base has up to
# date, for Dray (#1861). Usage: clone.sh <seconds>. $DRAY_BRANCH names the
# branch, none the repo's default. Leaves ~/.cache/dray-base/clone.status,
# done, failed or late (past <seconds>), with git's and gh's words in
# clone.log beside it. Run detached: a large repo outlasts a command's wait.
set -u
dir=$HOME/.cache/dray-base
if [ -z "${DRAY_CLONING:-}" ]; then
  mkdir -p "$dir"
  rm -f "$dir/clone.status"
  DRAY_CLONING=1 timeout -k 10 "$1" bash "$0" >"$dir/clone.log" 2>&1 </dev/null
  case $? in
    0) said=done ;;
    124 | 137) said=late ;;
    *) said=failed ;;
  esac
  rm -rf "$HOME/dray/.${DRAY_REPO#*/}.part"
  echo "$said" >"$dir/clone.status"
  exit 0
fi

export GIT_TERMINAL_PROMPT=0 GH_PROMPT_DISABLED=1 GH_NO_UPDATE_NOTIFIER=1
name=${DRAY_REPO#*/}
mkdir -p "$HOME/dray" && cd "$HOME/dray" || exit 1
signed_in=0
if gh auth token -h github.com >/dev/null 2>&1; then
  signed_in=1
  # The fetch below is plain git's, which asks gh for the login only so.
  gh auth setup-git -h github.com
else
  echo "dray: no GitHub sign-in here"
fi
if [ ! -d "$name/.git" ]; then
  # Moved into place whole, so a clone cut off is never taken for one.
  part=".$name.part"
  rm -rf "$part"
  [ "$signed_in" = 0 ] || gh repo clone "$DRAY_REPO" "$part" -- -q || rm -rf "$part"
  # Plain git reads a public repo whatever gh made of it.
  [ -d "$part/.git" ] || git clone -q "https://github.com/$DRAY_REPO.git" "$part" || exit 1
  mv -T "$part" "$name" || exit 1
fi

cd "$name" && git fetch -q origin || exit 1
git remote set-head origin -a >/dev/null 2>&1
branch=${DRAY_BRANCH:-}
[ -n "$branch" ] || branch=$(git symbolic-ref -q --short refs/remotes/origin/HEAD | sed 's,^origin/,,')
# A repo with no commits has no branch to be on.
[ -n "$branch" ] || exit 0
# Put on what GitHub has, whatever the last build left: an install rewrites a
# lockfile, and a pull over one, or over a branch pushed again, is refused.
if git rev-parse -q --verify "refs/remotes/origin/$branch" >/dev/null; then
  git checkout -q -f -B "$branch" "refs/remotes/origin/$branch"
elif git rev-parse -q --verify "refs/tags/$branch" >/dev/null; then
  git checkout -q -f --detach "refs/tags/$branch"
else
  echo "dray: no branch $branch"
  exit 1
fi
