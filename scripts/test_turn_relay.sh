#!/bin/bash
# Disposable local TURN service on the CI runner; no public listeners.
set -euo pipefail
work="$(mktemp -d)"
pid=""
cleanup() {
    if [[ -n "$pid" ]]; then kill "$pid" 2>/dev/null || true; wait "$pid" 2>/dev/null || true; fi
    rm -rf -- "$work"
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
# The relay needs a non-loopback interface for the WebRTC ICE agent.
address="$(ip -4 route get 192.0.2.1 | awk '{for(i=1;i<=NF;i++) if($i=="src"){print $(i+1);exit}}')"
test -n "$address"
export SHARECRAFT_TURN_URL="turn:$address:34780?transport=udp"
export SHARECRAFT_TURN_USERNAME=sharecraft-ci
export SHARECRAFT_TURN_PASSWORD="$(openssl rand -hex 24)"
# Bind only the runner interface, disable TLS/DTLS for this UDP-only fixture.
# Restrict relay destinations to the runner itself. No public relay is provisioned.
cat > "$work/turn.conf" <<EOF
listening-ip=$address
relay-ip=$address
listening-port=34780
min-port=49160
max-port=49200
realm=sharecraft-ci.invalid
lt-cred-mech
user=$SHARECRAFT_TURN_USERNAME:$SHARECRAFT_TURN_PASSWORD
no-tls
no-dtls
no-cli
no-multicast-peers
denied-peer-ip=0.0.0.0-255.255.255.255
allowed-peer-ip=$address
pidfile=$work/turn.pid
log-file=stdout
simple-log
EOF
turnserver -c "$work/turn.conf" > "$work/turn.log" 2>&1 &
pid=$!
ready=0
for _ in $(seq 1 50); do
    kill -0 "$pid"
    if ss -H -lun | grep -q ':34780 '; then ready=1; break; fi
    sleep 0.2
done
test "$ready" = 1
cargo test --locked --features webrtc-engine --lib webrtc_engine::tests::encrypted_session_over_turn_relay_only -- --ignored --exact
cargo test --locked --features webrtc-engine --bin sharecraft-signaling managed_turn_ -- --ignored --test-threads=1
