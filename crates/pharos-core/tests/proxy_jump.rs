use pharos_core::ssh::{SshServerConfig, proxy_jump::JumpRoute};

fn server(id: &str) -> SshServerConfig {
    serde_json::from_value(serde_json::json!({
        "id": id, "label": id, "host": format!("{id}.example.org"), "port": 22,
        "username": "deploy", "hostKeyFingerprint": format!("SHA256:{}", "A".repeat(43))
    }))
    .unwrap()
}

#[test]
fn old_profiles_remain_direct() {
    let route: JumpRoute = serde_json::from_str("{}").unwrap();
    assert!(route.resolve(&server("target"), &[]).unwrap().is_empty());
}

#[test]
fn explicit_order_is_preserved() {
    let servers = [server("inner"), server("outer")];
    let route: JumpRoute = serde_json::from_str(r#"{"jumpServerIds":["outer","inner"]}"#).unwrap();
    assert_eq!(
        route.resolve(&server("target"), &servers).unwrap(),
        [&servers[1], &servers[0]]
    );
}

#[test]
fn invalid_chains_never_fall_back_to_direct() {
    let target = server("target");
    let servers = [server("a"), server("b"), server("b"), target.clone()];
    for ids in [
        vec!["unknown"],
        vec!["a", "a"],
        vec!["target"],
        vec!["b"],
        vec!["a:22"],
        vec![""],
    ] {
        let route = JumpRoute {
            jump_server_ids: ids.into_iter().map(String::from).collect(),
        };
        assert!(route.resolve(&target, &servers).is_err());
    }
}

#[test]
fn reject_invalid_hops_and_targets() {
    let target = server("target");
    let jump = server("jump");
    let route = JumpRoute {
        jump_server_ids: vec!["jump".into()],
    };
    for bad in [
        SshServerConfig {
            port: 0,
            ..jump.clone()
        },
        SshServerConfig {
            host: "bad host".into(),
            ..jump.clone()
        },
        SshServerConfig {
            host_key_fingerprint: None,
            ..jump.clone()
        },
        SshServerConfig {
            host_key_fingerprint: Some("invalid".into()),
            ..jump.clone()
        },
    ] {
        assert!(route.resolve(&target, std::slice::from_ref(&bad)).is_err());
        assert!(
            route
                .resolve(
                    &SshServerConfig {
                        id: "target".into(),
                        host: if bad.host == jump.host {
                            target.host.clone()
                        } else {
                            bad.host.clone()
                        },
                        ..bad
                    },
                    std::slice::from_ref(&jump)
                )
                .is_err()
        );
    }
    for bad in [
        SshServerConfig {
            username: "root".into(),
            ..jump.clone()
        },
        SshServerConfig {
            host: "TARGET.example.org.".into(),
            ..jump
        },
    ] {
        assert!(route.resolve(&target, &[bad]).is_err());
    }
}

#[test]
fn audit_records_only_the_preflight_outcome_and_target() {
    let path = std::env::temp_dir().join(format!("pharos-jump-{}.log", std::process::id()));
    std::fs::File::create_new(&path).unwrap();
    let route = JumpRoute {
        jump_server_ids: vec!["private-hop".into()],
    };
    let target = server("target");
    route
        .prepare(&target, &[server("private-hop")], &path)
        .unwrap();
    assert!(route.prepare(&target, &[], &path).is_err());
    let log = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert!(log.contains("event=jump_validated"));
    assert!(log.contains("event=jump_rejected"));
    assert!(!log.contains("private-hop"));
    assert!(!log.contains("SHA256"));
}
