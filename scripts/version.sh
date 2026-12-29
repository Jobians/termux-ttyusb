#!/bin/sh
# Prints the version from a v* tag build, or 0.0.0 otherwise
set -eu

case "${GITHUB_REF:-}" in
    refs/tags/v*) echo "${GITHUB_REF#refs/tags/v}" ;;
    *) echo 0.0.0 ;;
esac
