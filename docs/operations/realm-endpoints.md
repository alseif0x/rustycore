# Reproducible Realm Endpoint Configuration

This guide documents how RustyCore resolves realm and instance endpoints across restarts (`#352`) without relying on undocumented machine-local `/etc/hosts` overrides or silent fallback addresses.

## Supported Configuration

Both `bnet-server` and `world-server` read realm endpoint metadata from `auth.realmlist`:

| Column | Role | Requirement |
|---|---|---|
| `address` | External client endpoint (`Realm` / `ConnectTo`) | Maintained DNS record or explicit routable IPv4/IPv6 address (never empty or `0.0.0.0`). |
| `localAddress` | LAN/local client endpoint | Explicit local/loopback IP (e.g. `127.0.0.1` or RFC 1918 LAN IP) or resolvable internal DNS name. |
| `localSubnetMask` | Subnet mask deciding `localAddress` vs `address` | Valid IPv4 subnet mask (e.g. `255.255.255.0`). |
| `port` | World TCP listener port | Non-zero TCP port matching `WorldServerPort` (default `8085`; QA sandbox `16885`). |

- **Production / remote realms:** configure `auth.realmlist.address` with a maintained public DNS record or explicit routable IP. Do **not** rely on a machine-local `/etc/hosts` entry to mask a broken DNS record; restarts on a fresh host will fail.
- **Local `qa_*` sandbox:** `tools/qa/sandbox.py reset` deterministically sets `qa_auth.realmlist` to `127.0.0.1:16885` so local sandboxes never depend on external DNS.

## Startup Failure Semantics

At startup, `world-server` (`crates/world-server/src/session_factory.rs`) resolves both `address` and `localAddress` before serving realm/instance redirects. If DNS resolution fails or an address is invalid:

- `world-server` **fails closed** and refuses to invent a loopback fallback or silently serve an unverified address.
- Run the read-only, secret-free diagnostic below before restarting a service or after updating DNS/firewall/realm rows.

## Diagnostic Command

```bash
# Human-readable check (all realms in auth.realmlist)
cargo run --locked -p rustycore-db -- endpoints --config worldserver.conf

# Machine-readable JSON check for one realm (secret-free; exit 0=ok, 3=endpoint invalid, 4=DB error)
cargo run --locked -p rustycore-db -- endpoints --config worldserver.conf --realm-id 1 --json
```

The command connects read-only to the configured `Login` (`auth`) database, resolves `address` and `localAddress`, checks `localSubnetMask` and `port`, and reports actionable remediation steps without printing credentials.
