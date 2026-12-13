---
title: Docker metrics in Prometheus
lang: en
---

# Docker metrics in Prometheus

This page describes the metrics Pharos reads from Prometheus when cAdvisor is available. Container states, health checks and logs provided by Docker are covered in the [server console guide](index.md#server-console).

## What is read

For each enabled Prometheus source, Pharos queries `/api/v1/query` with the authentication already configured for that source:

| Column | PromQL query (summary) |
| --- | --- |
| cAdvisor presence | `count(container_memory_working_set_bytes)` |
| name, image, CPU | `sum by (instance, server, job, name, image) (rate(container_cpu_usage_seconds_total{name!="",name!~".*[.]slice"}[2m])) * 100` |
| memory used | `sum by (instance, server, job, name) (container_memory_working_set_bytes{name!="",name!~".*[.]slice"})` |
| memory limit | `max by (instance, server, job, name) (container_spec_memory_limit_bytes{name!="",name!~".*[.]slice"})` |
| uptime | `max by (instance, server, job, name) (time() - container_start_time_seconds{name!="",name!~".*[.]slice"})` |
| last seen, image | `max by (instance, server, job, name, image) (time() - container_last_seen{name!="",name!~".*[.]slice"})` |
| restarts | `max by (instance, server, job, name) (container_restart_count{name!="",name!~".*[.]slice"})` (optional) |

The `.*[.]slice` filter excludes systemd cgroups without using the `\.` escape, which Prometheus rejects ("unknown escape sequence"). A Docker container literally named `some.thing.slice` would be hidden, which is an edge case.

Queries group by `instance`, `server` and `job`. A source such as promxy that aggregates several hosts therefore keeps two containers with the same name separate, even if both are scraped at the same `cadvisor:8080` address. The host shown is `server` when that label exists, otherwise `instance`.

## Display rules

- **No cAdvisor**: the presence query returns **no series** (not `0`), and the source is marked "cAdvisor unavailable". A source without cAdvisor is never confused with a host without containers.
- **Empty**: cAdvisor responds but reports no containers.
- **Partial**: if one or more container queries fail (refusal, timeout, authentication), the source becomes "Partial" and the missing metrics are listed. The affected columns show `—`. If **all** queries fail, the source is in error, not empty. The first Prometheus error message stays visible for diagnosis. A memory limit whose query failed shows `—`, never "no limit". The image comes from the CPU query or, failing that, from "last seen", so a CPU query failure does not make it disappear without explanation.
- **Missing field**: shown as `—`, never `0`.
- **Memory limit** of `0` or above `1e18` (the "unlimited" sentinel): shown as "no limit".
- **CPU**: percentage of one core, so `250 %` means 2.5 cores. It is not a percentage of the host.
- **State**: cAdvisor does not expose the Docker state. Pharos uses the age computed **by Prometheus** (`time() - container_last_seen`): "running" under 120 s, "stopped" beyond that, and "unknown" if the metric is missing. The PC clock is not involved, so a clock offset from the server does not distort the state. A container stopped long ago can disappear from the cAdvisor series entirely, and is then no longer listed.
- **Restarts**: standard cAdvisor does not publish a restart counter. The column stays at `—` unless the source exposes `container_restart_count`.
- **Many containers**: above **250 containers** per source, only the first 250 in the current sort order are shown, with an explicit banner. Use the text filter to reach the others.

## Errors

Each source is independent: a source that is unreachable or returns an HTTP error shows its message without hiding the others. Authentication errors are those of the Prometheus client.

## Known limits

- The display depends on the scrape interval: a very recent container can be missing from the first refresh.
- No history, no logs, and no per-core or per-network statistics.
- CPU is computed over a 2-minute window. A host with many containers produces as many series as cAdvisor publishes.
- The `name`, `image` and `server` labels come from cAdvisor and the scrape configuration. An exporter that names them differently is not covered.
