use crate::models::{HealthStatus, Locale, NodeMetrics, SourceSnapshot, Thresholds};

pub fn evaluate_node_health(node: &NodeMetrics, thresholds: &Thresholds) -> HealthStatus {
    if !node.up {
        return HealthStatus::Offline;
    }

    let mut worst = HealthStatus::Ok;

    if let Some(cpu) = node.cpu_percent {
        worst = worst.max(threshold_status(
            cpu,
            thresholds.cpu_warn,
            thresholds.cpu_crit,
        ));
    }
    if let Some(mem) = node.memory_percent {
        worst = worst.max(threshold_status(
            mem,
            thresholds.memory_warn,
            thresholds.memory_crit,
        ));
    }
    for disk in &node.disks {
        worst = worst.max(threshold_status(
            disk.percent,
            thresholds.disk_warn,
            thresholds.disk_crit,
        ));
    }

    worst
}

fn threshold_status(value: f64, warn: f64, crit: f64) -> HealthStatus {
    if value >= crit {
        HealthStatus::Critical
    } else if value >= warn {
        HealthStatus::Warning
    } else {
        HealthStatus::Ok
    }
}

/// Fleet status and the tray tooltip text, in the interface language.
pub fn evaluate_fleet_health(sources: &[SourceSnapshot], locale: Locale) -> (HealthStatus, String) {
    let (status, summary) = fleet_summary(sources);
    (status, summary.text(locale))
}

enum FleetSummary {
    NoSource,
    SourcesUnreachable(usize),
    NoServer,
    Offline {
        issues: usize,
        ok: usize,
        total: usize,
    },
    Critical(usize),
    Warning(usize),
    AllOk {
        ok: usize,
        total: usize,
    },
}

impl FleetSummary {
    fn text(&self, locale: Locale) -> String {
        // The fleet summary uses the singular for 1 and the plural for larger counts.
        let pick = |n: usize, one: &str, other: &str| {
            if n == 1 {
                one.to_string()
            } else {
                other.replace("{n}", &n.to_string())
            }
        };
        let body = match (locale, self) {
            (Locale::Fr, Self::NoSource) => "aucune source configurée".to_string(),
            (Locale::En, Self::NoSource) => "no source configured".to_string(),
            (Locale::Es, Self::NoSource) => "ninguna fuente configurada".to_string(),
            (Locale::Fr, Self::SourcesUnreachable(n)) => {
                pick(*n, "1 source injoignable", "{n} sources injoignables")
            }
            (Locale::En, Self::SourcesUnreachable(n)) => {
                pick(*n, "1 source unreachable", "{n} sources unreachable")
            }
            (Locale::Es, Self::SourcesUnreachable(n)) => {
                pick(*n, "1 fuente inaccesible", "{n} fuentes inaccesibles")
            }
            (Locale::Fr, Self::NoServer) => "aucun serveur remonté".to_string(),
            (Locale::En, Self::NoServer) => "no server reported".to_string(),
            (Locale::Es, Self::NoServer) => "ningún servidor reportado".to_string(),
            (Locale::Fr, Self::Offline { issues, ok, total }) => {
                format!("{issues} hors ligne ({ok}/{total} OK)")
            }
            (Locale::En, Self::Offline { issues, ok, total }) => {
                format!("{issues} offline ({ok}/{total} OK)")
            }
            (Locale::Es, Self::Offline { issues, ok, total }) => {
                format!("{issues} sin conexión ({ok}/{total} OK)")
            }
            (Locale::Fr, Self::Critical(n)) => {
                pick(*n, "1 alerte critique", "{n} alertes critiques")
            }
            (Locale::En, Self::Critical(n)) => pick(*n, "1 critical alert", "{n} critical alerts"),
            (Locale::Es, Self::Critical(n)) => pick(*n, "1 alerta crítica", "{n} alertas críticas"),
            (Locale::Fr, Self::Warning(n)) => pick(*n, "1 alerte", "{n} alertes"),
            (Locale::En, Self::Warning(n)) => pick(*n, "1 alert", "{n} alerts"),
            (Locale::Es, Self::Warning(n)) => pick(*n, "1 alerta", "{n} alertas"),
            (Locale::Fr, Self::AllOk { ok, total }) => format!("{ok}/{total} serveurs OK"),
            (Locale::En, Self::AllOk { ok, total }) => format!("{ok}/{total} servers OK"),
            (Locale::Es, Self::AllOk { ok, total }) => format!("{ok}/{total} servidores OK"),
            (Locale::De, Self::NoSource) => "keine Quelle eingerichtet".to_string(),
            (Locale::De, Self::SourcesUnreachable(n)) => pick(
                *n,
                "1 Quelle nicht erreichbar",
                "{n} Quellen nicht erreichbar",
            ),
            (Locale::De, Self::NoServer) => "keine Server gemeldet".to_string(),
            (Locale::De, Self::Offline { issues, ok, total }) => {
                format!("{issues} offline ({ok}/{total} OK)")
            }
            (Locale::De, Self::Critical(n)) => {
                pick(*n, "1 kritischer Alarm", "{n} kritische Alarme")
            }
            (Locale::De, Self::Warning(n)) => pick(*n, "1 Warnung", "{n} Warnungen"),
            (Locale::De, Self::AllOk { ok, total }) => format!("{ok}/{total} Server OK"),
            (Locale::PtBr, Self::NoSource) => "nenhuma fonte configurada".to_string(),
            (Locale::PtBr, Self::SourcesUnreachable(n)) => {
                pick(*n, "1 fonte inacessível", "{n} fontes inacessíveis")
            }
            (Locale::PtBr, Self::NoServer) => "nenhum servidor encontrado".to_string(),
            (Locale::PtBr, Self::Offline { issues, ok, total }) => {
                format!("{issues} offline ({ok}/{total} OK)")
            }
            (Locale::PtBr, Self::Critical(n)) => {
                pick(*n, "1 alerta crítico", "{n} alertas críticos")
            }
            (Locale::PtBr, Self::Warning(n)) => pick(*n, "1 alerta", "{n} alertas"),
            (Locale::PtBr, Self::AllOk { ok, total }) => format!("{ok}/{total} servidores OK"),
            (Locale::Nl, Self::NoSource) => "geen bron ingesteld".to_string(),
            (Locale::Nl, Self::SourcesUnreachable(n)) => {
                pick(*n, "1 bron onbereikbaar", "{n} bronnen onbereikbaar")
            }
            (Locale::Nl, Self::NoServer) => "geen servers gevonden".to_string(),
            (Locale::Nl, Self::Offline { issues, ok, total }) => {
                format!("{issues} offline ({ok}/{total} OK)")
            }
            (Locale::Nl, Self::Critical(n)) => {
                pick(*n, "1 kritieke waarschuwing", "{n} kritieke waarschuwingen")
            }
            (Locale::Nl, Self::Warning(n)) => pick(*n, "1 waarschuwing", "{n} waarschuwingen"),
            (Locale::Nl, Self::AllOk { ok, total }) => format!("{ok}/{total} servers OK"),
            (Locale::It, Self::NoSource) => "nessuna fonte configurata".to_string(),
            (Locale::It, Self::SourcesUnreachable(n)) => {
                pick(*n, "1 fonte irraggiungibile", "{n} fonti irraggiungibili")
            }
            (Locale::It, Self::NoServer) => "nessun server rilevato".to_string(),
            (Locale::It, Self::Offline { issues, ok, total }) => {
                format!("{issues} offline ({ok}/{total} OK)")
            }
            (Locale::It, Self::Critical(n)) => pick(*n, "1 avviso critico", "{n} avvisi critici"),
            (Locale::It, Self::Warning(n)) => pick(*n, "1 avviso", "{n} avvisi"),
            (Locale::It, Self::AllOk { ok, total }) => format!("{ok}/{total} server OK"),
        };
        format!("Pharos — {body}")
    }
}

fn fleet_summary(sources: &[SourceSnapshot]) -> (HealthStatus, FleetSummary) {
    if sources.is_empty() {
        return (HealthStatus::Unknown, FleetSummary::NoSource);
    }

    let mut total_nodes = 0usize;
    let mut ok_nodes = 0usize;
    let mut warn_nodes = 0usize;
    let mut crit_nodes = 0usize;
    let mut offline_nodes = 0usize;
    let mut source_errors = 0usize;

    for source in sources {
        if source.error.is_some() {
            source_errors += 1;
        }
        // A node with alerts turned off never changes the overall status.
        for node in source.nodes.iter().filter(|n| !n.alerts_muted) {
            total_nodes += 1;
            match node.status {
                HealthStatus::Ok => ok_nodes += 1,
                HealthStatus::Warning => warn_nodes += 1,
                HealthStatus::Critical => crit_nodes += 1,
                HealthStatus::Offline => offline_nodes += 1,
                HealthStatus::Unknown => {}
            }
        }
    }

    if source_errors > 0 && total_nodes == 0 {
        return (
            HealthStatus::Offline,
            FleetSummary::SourcesUnreachable(source_errors),
        );
    }
    if total_nodes == 0 {
        return (HealthStatus::Unknown, FleetSummary::NoServer);
    }
    if offline_nodes > 0 || source_errors > 0 {
        return (
            HealthStatus::Offline,
            FleetSummary::Offline {
                issues: offline_nodes + source_errors,
                ok: ok_nodes,
                total: total_nodes,
            },
        );
    }
    if crit_nodes > 0 {
        return (HealthStatus::Critical, FleetSummary::Critical(crit_nodes));
    }
    if warn_nodes > 0 {
        return (HealthStatus::Warning, FleetSummary::Warning(warn_nodes));
    }
    (
        HealthStatus::Ok,
        FleetSummary::AllOk {
            ok: ok_nodes,
            total: total_nodes,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::DiskMetrics;

    fn sample_node(up: bool, cpu: f64, mem: f64, disk: f64) -> NodeMetrics {
        NodeMetrics {
            instance: "arcturus:9100".to_string(),
            display_name: "arcturus".to_string(),
            hostname: "arcturus".to_string(),
            up,
            status: HealthStatus::Unknown,
            cpu_percent: Some(cpu),
            memory_used_bytes: Some(4_000_000_000),
            memory_total_bytes: Some(16_000_000_000),
            memory_percent: Some(mem),
            load1: Some(0.2),
            load5: Some(0.3),
            load15: Some(0.4),
            uptime_seconds: Some(3600),
            net_rx_bytes_per_sec: Some(1024.0),
            net_tx_bytes_per_sec: Some(512.0),
            disks: vec![DiskMetrics {
                mount: "/".to_string(),
                used_bytes: 50,
                total_bytes: 100,
                percent: disk,
            }],
            cpu_history: Vec::new(),
            memory_history: Vec::new(),
            alerts_muted: false,
        }
    }

    #[test]
    fn node_health_respects_thresholds_and_offline() {
        let t = Thresholds::default();
        assert_eq!(
            evaluate_node_health(&sample_node(true, 12.0, 45.0, 60.0), &t),
            HealthStatus::Ok
        );
        assert_eq!(
            evaluate_node_health(&sample_node(true, 76.0, 45.0, 60.0), &t),
            HealthStatus::Warning
        );
        assert_eq!(
            evaluate_node_health(&sample_node(true, 12.0, 45.0, 92.0), &t),
            HealthStatus::Critical
        );
        assert_eq!(
            evaluate_node_health(&sample_node(false, 99.0, 99.0, 99.0), &t),
            HealthStatus::Offline
        );
    }

    #[test]
    fn fleet_health_aggregates_statuses() {
        let (st, msg) = evaluate_fleet_health(&[], Locale::Fr);
        assert_eq!(st, HealthStatus::Unknown);
        assert_eq!(msg, "Pharos — aucune source configurée");
        assert_eq!(
            evaluate_fleet_health(&[], Locale::En).1,
            "Pharos — no source configured"
        );

        let mut n1 = sample_node(true, 20.0, 40.0, 50.0);
        n1.status = HealthStatus::Ok;
        let mut n2 = sample_node(true, 80.0, 40.0, 50.0);
        n2.instance = "srv-alpha:9100".to_string();
        n2.status = HealthStatus::Warning;

        let snap = SourceSnapshot {
            source_id: "lan".to_string(),
            source_name: "LAN".to_string(),
            url: "http://192.168.50.2:9090".to_string(),
            status: HealthStatus::Warning,
            error: None,
            fetched_at_unix: 100,
            nodes: vec![n1, n2],
        };
        let (st, msg) = evaluate_fleet_health(std::slice::from_ref(&snap), Locale::Fr);
        assert_eq!(st, HealthStatus::Warning);
        assert_eq!(msg, "Pharos — 1 alerte");
        assert_eq!(
            evaluate_fleet_health(std::slice::from_ref(&snap), Locale::Es).1,
            "Pharos — 1 alerta"
        );
        for (locale, expected) in [
            (Locale::De, "Pharos — 1 Warnung"),
            (Locale::PtBr, "Pharos — 1 alerta"),
            (Locale::Nl, "Pharos — 1 waarschuwing"),
            (Locale::It, "Pharos — 1 avviso"),
        ] {
            assert_eq!(
                evaluate_fleet_health(std::slice::from_ref(&snap), locale),
                (HealthStatus::Warning, expected.to_string())
            );
        }

        // Alerts turned off on the warning node: it no longer counts.
        let mut muted = snap;
        muted.nodes[1].alerts_muted = true;
        let (st, msg) = evaluate_fleet_health(&[muted], Locale::En);
        assert_eq!(st, HealthStatus::Ok);
        assert_eq!(msg, "Pharos — 1/1 servers OK");
    }
}
