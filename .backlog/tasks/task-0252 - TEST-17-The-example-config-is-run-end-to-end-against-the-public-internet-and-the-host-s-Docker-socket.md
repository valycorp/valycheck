---
id: TASK-0252
title: 'TEST-17: The example config is run end to end against the public internet and the host''s Docker socket'
status: Done
assignee: []
created_date: '2026-12-05 20:08'
updated_date: '2026-12-05 20:47'
labels:
  - code-review-rust
  - test
dependencies: []
parent_task_id: 'TASK-0298'
modified_files:
  - tests/e2e/binary.rs
priority: low
ordinal: 1000
dedup_key: 'TEST-17:tests/e2e/binary.rs:the_example_config_runs_and_serves_metrics_monitors'
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
**File**: `tests/e2e/binary.rs:30-52` (`the_example_config_runs_and_serves_metrics_monitors`), with `examples/valycheck.toml`

**What**: The test starts the binary with `examples/valycheck.toml` unchanged. Its monitors point at `https://example.com`, `api.example.com`, `db.example.com`, the resolver `1.1.1.1:53`, `192.0.2.1` (ping), `switch.example.com` on UDP 161 (SNMP), `mqtt.example.com` and the default Docker socket `/var/run/docker.sock`. Each monitor starts after a jitter inside its interval, so in a given run some of them open real connections. The test itself asserts only that `/healthz` answers and that `/metrics/monitors` lists eight names.

**Why it matters**: The suite is otherwise hermetic (loopback fixtures, ephemeral ports, temporary directories). Here it sends DNS, TLS, ICMP and UDP traffic to third parties and, on a host with Docker, asks the daemon about a container. What happens differs between a laptop, a CI runner and a machine without network.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 The test runs the example config rewritten for the sandbox (hosts, URLs and resolvers replaced by loopback addresses and the Docker `host` by a temporary socket, or every interval lengthened so that no check is due while the test runs) and still reads `examples/valycheck.toml`, so the shipped file stays what is tested
- [x] #2 No test under `tests/` opens a connection to a host other than loopback

<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
tests/e2e/binary.rs: the_example_config_runs_and_serves_metrics_monitors still reads examples/valycheck.toml and runs it rewritten: every check's URL, host, port and resolver, the [smtp] server and the receivers' webhook URLs point at 127.0.0.1 on a port nothing listens on, and the Docker check at the mock socket fixture. A check kind the rewrite does not know fails the test instead of reaching the network.
<!-- SECTION:NOTES:END -->
