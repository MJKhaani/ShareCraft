# Diagnostics
Run sharecraft doctor and sharecraft --version; then sharecraft probe with a LANDrop peer visible on the same LAN. Doctor currently checks local UDP broadcast/multicast membership and TCP loopback. A PASS does not prove remote access. Use a trusted LAN; no firewall changes are automatic. A probe is unauthenticated; manual IP and a verified public key are required for send-text.

| Platform | Default log directory | Local commands |
|---|---|---|
| Windows | %LOCALAPPDATA%\ShareCraft\Logs | Get-Content "$env:LOCALAPPDATA\ShareCraft\Logs\sharecraft.log" -Tail 100; Get-NetUDPEndpoint; Get-NetTCPConnection; Test-NetConnection PEER -Port 52638 |
| macOS | ~/Library/Logs/ShareCraft | tail -n 100 ~/Library/Logs/ShareCraft/sharecraft.log; lsof -nP -iUDP:52637; nc -vz PEER 52638 |
| Linux | $XDG_STATE_HOME/sharecraft/logs or ~/.local/state/sharecraft/logs | tail -n 100 ~/.local/state/sharecraft/logs/sharecraft.log; ss -lunp; ss -ltnp; ip addr |
| FreeBSD | same XDG convention | sockstat -4 -l; ifconfig; nc -vz PEER 52638 |
| OpenBSD/NetBSD | same XDG convention | netstat -an; ifconfig; nc -vz PEER 52638 |

Set SHARECRAFT_LOG_DIR to override (PowerShell: $env:SHARECRAFT_LOG_DIR='C:\Temp\ShareCraft'; POSIX: export SHARECRAFT_LOG_DIR=/path). Log records contain Unix timestamp and event; approximate 1 MiB rotation retains previous file. Current logs are best-effort and not multi-process coordinated. Check console for detailed error. Share only redacted logs, OS/version, commands and reproduction steps; don't share keys, codes or content. On Windows inspect firewall private-network rules; macOS verify Local Network permission if offered; Linux/BSD check host firewall, multicast interface, VLAN/client isolation. UDP 52637 and selected TCP port are separate. No internet required for direct TCP. The initial receiver does not announce itself; use its printed address/key.
