use super::*;
use operit_host_native_storage::NativeRuntimeStorageHost;

#[test]
fn native_capabilities_detach_independently_without_changing_other_sources() {
    let mut modules = Modules::default();
    assert!(modules.disabled_tools().is_empty());
    assert!(modules.check_codex().is_ok());
    modules.set("browser", false, 1).unwrap();
    assert_eq!(modules.disabled_tools(), vec!["operate_moss_browser"]);
    modules.set("media", false, 1).unwrap();
    assert!(modules.disabled_tools().contains(&"preview_moss_avatar"));
    modules.set("browser", true, 1).unwrap();
    assert!(!modules.disabled_tools().contains(&"operate_moss_browser"));
    modules.set("codex", false, 1).unwrap();
    assert!(modules.check_codex().is_err());
    assert!(modules.native_memory && modules.projects && modules.avatar);
    assert!(modules.set("unregistered", true, 1).is_err());
}

#[tokio::test]
async fn only_explicit_local_grants_are_advertised_and_stale_edits_do_not_win() {
    let root = std::env::temp_dir().join(format!("operit-moss-ext-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let host = NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces"));
    assert!(advertised(&host).unwrap().is_empty());
    assert_eq!(visual(&host).unwrap(), "constellation");
    let saved = update(&host, Some("initial"), |s| {
        s.modules.set("native_memory", false, 20)?;
        s.bindings.insert(
            "coread".into(),
            Binding {
                target: "auto".into(),
                enabled: true,
                server: "library".into(),
            },
        );
        Ok(())
    })
    .await
    .unwrap();
    assert_ne!(saved.revision, "initial");
    assert!(update(&host, Some("initial"), |s| s.modules.set(
        "native_memory",
        true,
        40
    ))
    .await
    .is_err());
    assert!(!modules(&host).unwrap().native_memory);
    let items = advertised(&host).unwrap();
    assert_eq!(items.len(), 1);
    assert!(!items[0].contains("library"));
    let changed = update(&host, Some(&saved.revision), |s| {
        s.modules.set("native_memory", true, 60)?;
        s.visual = "plain".into();
        s.bindings.get_mut("coread").unwrap().enabled = false;
        Ok(())
    })
    .await
    .unwrap();
    assert_eq!(changed.modules.native_memory_since, 60);
    assert_eq!(visual(&host).unwrap(), "plain");
    assert!(advertised(&host).unwrap().is_empty());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn extension_operations_are_closed_and_distinct() {
    let mut names = std::collections::BTreeSet::new();
    for spec in CONNECTORS {
        assert!(names.insert(spec.id));
        let empty = spec.view(None);
        assert_eq!(empty["enabled"], false);
        assert_eq!(empty["server"], "");
        assert_eq!(empty["target"], "auto");
        let example = match spec.argument {
            "none" => "",
            "book_id" => "8",
            "query" => "杭州",
            _ => panic!("unknown argument"),
        };
        assert!(spec.arguments(example).is_ok());
        assert!(spec.arguments("input\nwith controls").is_err());
    }
    assert_eq!(names.len(), catalog::SERVICES.iter().map(|s|s.operations.len()).sum::<usize>());
    for provider in catalog::SERVICES {
        for (method, _) in provider.operations {
            assert_eq!(CONNECTORS.iter().filter(|c|c.provider==provider.id && c.method==*method).count(),1);
        }
    }
    assert!(catalog::get("moss-memory").unwrap().arguments("password: sample").is_err());
    assert!(catalog::get("server:save").is_err());
    assert!(catalog::get("ombre-brain")
        .unwrap()
        .arguments(&"a".repeat(201))
        .is_err());
    assert!(!valid_visual("toolpkg:garbage"));
    assert!(valid_visual(r#"toolpkg:["user.example","entry"]"#));
    assert!(serde_json::from_value::<Command>(json!({
        "action":"run","id":"coread","input":"","expectedRevision":"a","server":"x"
    }))
    .is_err());
}
