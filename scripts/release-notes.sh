#!/bin/sh
# Prints the notes for the tag being released. Needs the full git history.
set -eu

PREVIOUS_TAG=$(git describe --tags --abbrev=0 --match 'v*' "$GITHUB_REF_NAME^" 2>/dev/null || true)

echo "64-bit ARM Termux, CH340 tested; CP210x, FT232R and CDC-ACM untested."
echo
git log --no-merges --invert-grep --grep='^Release ' --pretty='- %s' \
    "${PREVIOUS_TAG:+$PREVIOUS_TAG..}$GITHUB_REF_NAME"
