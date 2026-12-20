#!/bin/bash
# Verify real native executable rejects invalid selection before GUI initialization.
set -euo pipefail
binary="$1"
test -x "$binary"
for selection in relative https://example.org/file --help; do
    if "$binary" --native-selection "$selection"; then
        echo "Invalid native selection was accepted" >&2
        exit 1
    fi
done
if "$binary" --native-selection; then
    echo "Empty native selection was accepted" >&2
    exit 1
fi
