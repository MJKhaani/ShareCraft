#!/bin/sh
# Finder Quick Action: configure input as files or folders, pass input as arguments.
# Invoke the installed application via Launch Services, with no shell expansion.
set -eu
if [ "$#" -eq 0 ]; then
    echo "Select files or folders first." >&2
    exit 2
fi
if [ "$#" -gt 1024 ]; then
    echo "Select at most 1024 items." >&2
    exit 2
fi
for item do
    case "$item" in
        /*) ;;
        *) echo "Selection must contain absolute local paths." >&2; exit 2 ;;
    esac
done
# Do not use --args: Launch Services delivers document-open events to an already
# running app as well as a cold launch. The application stages the selection.
/usr/bin/open -b com.sharecraft.desktop "$@"
