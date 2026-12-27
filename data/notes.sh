#!/bin/sh
# Print what CHANGELOG.md says about one version. Fails when it says nothing.
awk -v v="## $1" '$0 == v { on = 1; next } /^## / { on = 0 } on && (NF || said) { print; said = 1 } END { exit !said }' "$(dirname "$0")/../CHANGELOG.md"
