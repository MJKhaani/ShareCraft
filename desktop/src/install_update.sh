# Run via /bin/sh. SC_DIR is the private staging directory for this attempt.
while kill -0 "$SC_PID" 2>/dev/null; do sleep 1; done
app=$SC_TARGET
if [ "$SC_OS" = macos ]; then
    # Start the bundle executable directly so we monitor the actual child.
    app="$SC_TARGET/Contents/MacOS/sharecraft-desktop"
fi
backup="$SC_DIR/previous"
if ! /bin/mv "$SC_TARGET" "$backup"; then
    "$app" &
    exit 1
fi
if /bin/mv "$SC_NEW" "$SC_TARGET"; then
    SC_STARTUP_DIR="$SC_DIR" "$app" &
    child=$!
    remaining=45
    while [ "$remaining" -gt 0 ] && kill -0 "$child" 2>/dev/null; do
        if [ -f "$SC_DIR/ready-$child" ]; then
            /bin/rm -rf "$SC_DIR"
            exit 0
        fi
        sleep 1
        remaining=$((remaining - 1))
    done
    # Never move a running replacement back into the staging directory.
    if kill -0 "$child" 2>/dev/null; then
        kill "$child" 2>/dev/null || :
        sleep 1
        if kill -0 "$child" 2>/dev/null; then kill -KILL "$child" 2>/dev/null || :; fi
    fi
    wait "$child" 2>/dev/null || :
    /bin/mv "$SC_TARGET" "$SC_NEW" || exit 1
fi
/bin/mv "$backup" "$SC_TARGET" || exit 1
"$app" &
exit 1
