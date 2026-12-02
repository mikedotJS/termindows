#!/usr/bin/env zsh
# Runs zsh's own test suite (Test/*.ztst from the zsh sources) with the zsh on PATH, and writes
# one line per test file: "<file> pass|fail|skip". tests/realzsh.js (mode "suite") runs it inside
# termindows and compares with a run outside it.
#   zsh -f tests/zsh-suite.zsh <zsh-source-dir> <results-file>
emulate -L zsh
local src=${1:A} out=${2:A}
local exe=${commands[zsh]}
local work=$(mktemp -d)
: > $out
local f rc
for f in $src/Test/*.ztst(N); do
  # Each file in a fresh scratch directory, as `make check` does; output goes to the terminal.
  ( cd $work && ZTST_srcdir=$src/Test ZTST_exe=$exe $exe +Z -f $src/Test/ztst.zsh $f )
  rc=$?
  case $rc in
    0) print -r -- "${f:t} pass" >> $out ;;
    2) print -r -- "${f:t} skip" >> $out ;;
    *) print -r -- "${f:t} fail" >> $out ;;
  esac
done
rm -rf $work
print -r -- "zsh test suite: $(grep -c ' pass$' $out) passed, $(grep -c ' fail$' $out) failed, $(grep -c ' skip$' $out) skipped"
