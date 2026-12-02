#!/usr/bin/env bash
# zsh's own test suite, one script at a time, each under a time limit.
#   tests/zsh-suite.sh <zsh source tree> [<i>/<n>]
# The tree's own build is tested (make check), or with ZSH_SUITE_EXE an installed zsh is, against
# the tree's Test/ scripts (no build needed).
# With <i>/<n> only every n-th script from the i-th (0-based) runs: CI splits the suite into
# parallel jobs that way.
# `make check` runs every Test/*.ztst in one go and prints nothing until the end, so one
# hung script stalls everything silently. Here each script runs as `make check TESTNUM=<name>`
# under `timeout`, and gets one result line:
#   zsh-suite: <name> ok|FAIL|skip|TIMEOUT (<seconds>s)
# then a summary:
#   zsh-suite: <n> ok, <n> failed, <n> skipped, <n> timed out
# tests/realzsh.js (suite mode) runs this same script inside termindows and compares the lines.
src=${1:?usage: zsh-suite.sh <zsh source tree> [<i>/<n>]}
shard=${2:-0/1}; si=${shard%/*}; sn=${shard#*/}
limit=${ZSH_TEST_TIMEOUT:-300}
# A command name, resolved here: an absolute POSIX path in the environment gets rewritten into a
# Windows one when it passes through Git Bash on its way into termindows.
[ -n "$ZSH_SUITE_EXE" ] && ZSH_SUITE_EXE=$(command -v "$ZSH_SUITE_EXE")
ok=0 failed=0 skipped=0 timedout=0
log=$(mktemp); trap 'rm -f "$log"' EXIT
k=-1
for f in "$src"/Test/*.ztst; do
  k=$((k + 1)); [ $((k % sn)) -eq "$si" ] || continue
  name=$(basename "$f" .ztst)
  t0=$(date +%s)
  echo "zsh-suite: start $name"
  # --foreground: the tests run interactive zsh with job control on the terminal; in timeout's own
  # (background) process group they would be stopped by SIGTTOU. Stdin stays the terminal, as
  # under make check. The output goes to a file, not $(...): a command substitution would wait
  # for every process holding the pipe, including a hung test's zsh that timeout does not kill.
  if [ -n "$ZSH_SUITE_EXE" ]; then
    # An installed zsh (MSYS2's): what make check does, with that zsh and its own modules
    # (make check installs the modules in Test/Modules, and some scripts load them from there).
    if [ ! -d "$src/Test/Modules/zsh" ]; then
      mods=$("$ZSH_SUITE_EXE" -fc 'print -r -- $module_path[1]')
      mkdir -p "$src/Test/Modules" && cp -r "$mods"/. "$src/Test/Modules/"
    fi
    (cd "$src/Test" && ZTST_testlist="./$name.ztst" ZTST_srcdir=. ZTST_exe="$ZSH_SUITE_EXE" \
      timeout --foreground -k 10 "$limit" "$ZSH_SUITE_EXE" +Z -f ./runtests.zsh) > "$log" 2>&1
  else
    timeout --foreground -k 10 "$limit" make -s -C "$src" check TESTNUM="$name" > "$log" 2>&1
  fi
  code=$?
  if [ $code -eq 124 ] || [ $code -eq 137 ]; then
    r=TIMEOUT; timedout=$((timedout + 1))
    echo "    still running:"; ps -ef 2>/dev/null | grep -E 'Src/zsh|ztst|runtests|make' | grep -v grep | sed 's/^/    /' | head -n 10
    tail -n 15 "$log" | sed 's/^/    /'
    # --foreground only kills the direct child: end the test's own zsh processes too.
    pkill -KILL -f 'Src/zsh|ztst\.zsh|runtests\.zsh' 2>/dev/null
  elif grep -q '^1 successful test script, 0 failures, 0 skipped' "$log"; then
    r=ok; ok=$((ok + 1))
  elif grep -q '^0 successful test scripts, 0 failures, 1 skipped' "$log"; then
    r=skip; skipped=$((skipped + 1))
  else
    r=FAIL; failed=$((failed + 1))
    tail -n 60 "$log" | sed 's/^/    /'
  fi
  echo "zsh-suite: $name $r ($(( $(date +%s) - t0 ))s)"
done
echo "zsh-suite: $ok ok, $failed failed, $skipped skipped, $timedout timed out"
