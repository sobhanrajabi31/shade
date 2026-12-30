# Security Policy

## Supported Versions

Security fixes are provided for the latest official release series.

| Version | Supported |
| --- | --- |
| `>= 0.1.0` | Yes |

## Reporting a Vulnerability

Please **do not** report security vulnerabilities through public GitHub issues.

Use GitHub Private Vulnerability Reporting instead:
[Report a vulnerability](https://github.com/sobhanrajabi31/shade/security/advisories/new)

Include as much of the following as possible:
- Affected version (`shade --version`) and operating system
- Component involved (`shade-net`, `shade-geo`, `shade-cli`, or CI/release pipeline)
- Steps to reproduce or a minimal proof of concept
- Potential impact (IP, DNS, IPv6, WebRTC, LAN/loopback, or disk-trace leak)

## Security Model

- **Fail-closed gateway & Kill-Switch:** Local SOCKS5 gateway binds `127.0.0.1:<port>` (`CONNECT` only; `BIND` and `UDP ASSOCIATE` rejected with `0x07`). Traffic is blocked while `Armed` or `Tripped`, and `trip()` atomically severs all live TCP pairs.
- **Encrypted tunnel DNS:** Default RFC 8484 DoH resolver uses IP-literal endpoints (`1.1.1.1`, `8.8.8.8`, `9.9.9.9`) with `ARCOUNT = 0` (zero EDNS Client Subnet) and a RAM-only TTL cache (`30-300s`).
- **Destination policy:** Rejects loopback, `RFC1918`, `CGNAT`, link-local, multicast, reserved ranges, IPv6 dual-stack (by default), internal hostnames, and DNS-rebinding resolutions (`REP=0x02`).
- **GeoIP integrity:** Downloads only from allowlisted GitHub HTTPS hosts (`github.com`, `*.githubusercontent.com`), verifies both compressed `.mmdb.gz` and extracted `.mmdb` SHA-256 digests in constant time, validates MMDB v2 parsing, and replaces the local file atomically.
- **Release checksums:** Every GitHub Release publishes `SHA256SUMS.txt` covering all platform archives, source archive, and GeoIP assets.

## Out of Scope

- Gatekeeper / SmartScreen warnings on ad-hoc signed or unsigned community builds.
- ASN or datacenter reputation of an upstream VPN server IP.
