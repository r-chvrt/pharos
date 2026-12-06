use crate::models::{HealthStatus, NodeMetrics, SourceSnapshot, Thresholds};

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

pub fn evaluate_fleet_health(sources: &[SourceSnapshot]) -> (HealthStatus, String) {
    if sources.is_empty() {
        return (
            HealthStatus::Unknown,
            "Pharos — aucune source configurée".to_string(),
        );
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
        for node in &source.nodes {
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
            format!("Pharos — {source_errors} source(s) injoignable(s)"),
        );
    }

    if total_nodes == 0 {
        return (
            HealthStatus::Unknown,
            "Pharos — aucun serveur remonté".to_string(),
        );
    }

    if offline_nodes > 0 || source_errors > 0 {
        let issues = offline_nodes + source_errors;
        return (
            HealthStatus::Offline,
            format!("Pharos — {issues} hors ligne ({ok_nodes}/{total_nodes} OK)"),
        );
    }

    if crit_nodes > 0 {
        return (
            HealthStatus::Critical,
            format!("Pharos — {crit_nodes} alerte(s) critique(s)"),
        );
    }

    if warn_nodes > 0 {
        return (
            HealthStatus::Warning,
            format!("Pharos — {warn_nodes} alerte(s)"),
        );
    }

    (
        HealthStatus::Ok,
        format!("Pharos — {ok_nodes}/{total_nodes} serveurs OK"),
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
        let (st, msg) = evaluate_fleet_health(&[]);
        assert_eq!(st, HealthStatus::Unknown);
        assert!(msg.contains("aucune source"));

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
        let (st, msg) = evaluate_fleet_health(&[snap]);
        assert_eq!(st, HealthStatus::Warning);
        assert!(msg.contains("1 alerte"));
    }
}
