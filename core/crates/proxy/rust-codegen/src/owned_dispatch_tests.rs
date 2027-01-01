use super::*;
use std::process::Command;

/// Builds a non-cloneable locked service model with both capture and synchronous calls.
fn fixture_object() -> SourceObject {
    let methods = [
        ("run", true, CallProtocol::Unit),
        (
            "fail",
            true,
            CallProtocol::ResultUnit {
                error_type: "String".into(),
            },
        ),
        ("nativeUnit", true, CallProtocol::ResultUnit { error_type: "operit_link::CoreLinkError".into() }),
        ("nativeSyncUnit", false, CallProtocol::ResultUnit { error_type: "operit_link::CoreLinkError".into() }),
        ("nativeValue", true, CallProtocol::ResultValue { value_type: "operit_link::CoreValue".into(), error_type: "operit_link::CoreLinkError".into() }),
        ("nativeSyncValue", false, CallProtocol::ResultValue { value_type: "operit_link::CoreValue".into(), error_type: "operit_link::CoreLinkError".into() }),
        ("touch", false, CallProtocol::Unit),
        ("linkFail", true, CallProtocol::ResultUnit { error_type: "operit_link::CoreLinkError".into() }),
        ("linkFailSync", false, CallProtocol::ResultUnit { error_type: "operit_link::protocol::CoreLinkError".into() }),
        ("linkValueFail", true, CallProtocol::ResultValue { value_type: "String".into(), error_type: "operit_link::CoreLinkError".into() }),
        ("linkValueFailSync", false, CallProtocol::ResultValue { value_type: "String".into(), error_type: "operit_link::CoreLinkError".into() }),
    ]
    .into_iter()
    .map(|(name, owned, protocol)| SourceMethod {
        name: name.into(),
        sdk_exposed: false,
        args: if name == "run" {
            vec![SourceArg {
                name: "label".into(),
                ty: "&str".into(),
            }]
        } else {
            vec![]
        },
        rust_return_type: "()".into(),
        is_async: owned,
        returns_owned_future: owned,
        cfg_attrs: vec![],
        doc_lines: vec![],
        protocol: MethodProtocol::Call(protocol),
    })
    .collect();
    SourceObject {
        object_id: "core/test".into(),
        schema_key: "test".into(),
        dispatch_name: "test".into(),
        full_type: "Subject".into(),
        access: ObjectAccess::ContextGetInstanceArcSwapConstruct,
        path_match: ObjectPathMatch::Exact,
        methods,
    }
}

/// Both preference constructor forms must bind to the Core handling this request.
#[test]
fn storage_constructors_use_the_dispatch_owners_host() {
    for (access, name, arity) in [
        (ObjectAccess::RuntimeStorageConstruct, "withStorage", 1),
        (ObjectAccess::StorePathsRuntimeStorageConstruct, "newWithStorage", 2),
    ] {
        let mut object = fixture_object();
        object.access = access;
        let constructor = &mut object.methods[0];
        constructor.name = name.into();
        constructor.args = (0..arity).map(|index| SourceArg {
            name: format!("arg{index}"), ty: "Storage".into(),
        }).collect();
        for is_async in [false, true] {
            object.methods[0].is_async = is_async;
            let generated = render_object_constructor(&object, &[]);
            assert_eq!(generated.is_async, is_async);
            assert_eq!(generated.setup.contains(").await;"), is_async);
            assert!(generated.setup.contains("proxy.hostManager.runtimeStorageHost.clone()"));
            assert!(generated.setup.contains("CoreLinkError::internal"));
            assert!(!generated.setup.contains("defaultRuntimeStorageHost"));
        }
    }
}

/// A synchronous storage factory can expose an async flow and its initial snapshot.
#[test]
fn sync_storage_factory_dispatches_async_watches() {
    let mut object = fixture_object();
    object.access = ObjectAccess::RuntimeStorageConstruct;
    object.methods.truncate(2);
    let factory = &mut object.methods[0];
    factory.name = "withStorage".into();
    factory.is_async = false;
    factory.returns_owned_future = false;
    factory.protocol = MethodProtocol::Unsupported("associated factory".into());
    let watch = &mut object.methods[1];
    watch.name = "functionModelBindingFlow".into();
    watch.returns_owned_future = false;
    watch.protocol = MethodProtocol::Watch(WatchProtocol {
        snapshot_type: Some("String".into()), item_type: "String".into(),
        stream: WatchStreamProtocol::JsonState { fallible: true },
    });
    let constructors = [(&object, render_object_constructor(&object, &[]))];
    let stream = render_async_constructor_watches(&constructors, DispatchMode::Watch);
    let snapshot = render_async_constructor_watches(&constructors, DispatchMode::WatchSnapshot);
    assert!(stream.contains("generated_dispatch_test_watch_async(&mut object, request, proxy.streamAttachmentAdopter()).await"));
    assert!(snapshot.contains("generated_dispatch_test_watch_snapshot_async(&mut object, &request).await"));
}

/// Refuses implicit object snapshots before producing unsafe or unexpectedly expensive dispatch.
#[test]
#[should_panic(expected = "must return impl Future<Output = T> + 'static")]
fn borrowed_async_method_on_locked_object_is_rejected() {
    let mut object = fixture_object();
    object.methods[0].returns_owned_future = false;
    render_constructed_dispatch(&object, DispatchMode::Call);
}

/// Builds the two shared receiver access strategies used by application and chat dispatch.
fn shared_accesses() -> [ObjectAccess; 2] {
    [ObjectAccess::Application, ObjectAccess::ResolvedHolder {
        holder_field: "chatRuntimeHolder".into(), resolver_method: "resolve".into(), proxy_aliases: vec![],
    }]
}

/// Refuses borrowed calls, watch setup and pushes on every shared receiver strategy.
#[test]
fn shared_receiver_dispatch_rejects_borrowing_futures() {
    for access in shared_accesses() {
        for protocol in [
            MethodProtocol::Call(CallProtocol::Unit),
            MethodProtocol::Watch(WatchProtocol {
                snapshot_type: Some("String".into()), item_type: "String".into(),
                stream: WatchStreamProtocol::JsonState { fallible: false },
            }),
            MethodProtocol::ReverseStream(ReverseStreamProtocol {
                argument_name: "input".into(), item_type: "String".into(),
            }),
        ] {
            let mut object = fixture_object();
            object.access = access.clone();
            object.methods.truncate(1);
            object.methods[0].returns_owned_future = false;
            object.methods[0].protocol = protocol;
            let failure = std::panic::catch_unwind(|| render_core_proxy_dispatch(&[object])).unwrap_err();
            let message = failure.downcast_ref::<String>().expect("ownership diagnostic");
            assert!(message.contains("must return impl Future<Output = T> + 'static"));
        }
    }
}

/// Unsupported associated functions never enter dispatch and cannot retain a receiver guard.
#[test]
fn shared_receiver_ignores_non_dispatchable_associated_functions() {
    let mut object = fixture_object();
    object.methods[0].returns_owned_future = false;
    object.methods[0].protocol = MethodProtocol::Unsupported("associated factory".into());
    assert_owned_shared_methods(&object);
}

/// Shared dispatch captures calls, snapshots and watch setup before releasing the guard.
#[test]
fn shared_dispatch_awaits_only_captured_operations() {
    let mut application = fixture_object();
    application.access = ObjectAccess::Application;
    application.schema_key = "application".into();
    application.dispatch_name = "application".into();
    application.object_id = "core/application".into();
    let mut holder = fixture_object();
    holder.access = shared_accesses()[1].clone();
    let source = render_core_proxy_dispatch(&[application, holder]);
    for receiver in ["&mut application", "object"] {
        assert!(source.contains(&format!("_capture({receiver}, request)?\n        }};\n        return pending.await;")));
        assert!(source.contains(&format!("_watch_snapshot_capture({receiver}, &request)?\n        }};\n        let value = pending.await?;")));
        assert!(source.contains(&format!("_watch_capture({receiver}, request, proxy.streamAttachmentAdopter())?\n        }};\n        return pending.await;")));
    }
    assert!(!source.contains("_watch_async(object, request"));
    assert!(!source.contains("_watch_async(&mut application, request"));
    assert!(!source.contains("_call(object, request)"));
    assert!(!source.contains("_call(&mut application, request)"));
}

/// Compiles and executes the actual generated dispatcher against a non-Clone, reentrant fixture.
#[test]
fn generated_capture_releases_lock_and_owns_operation_lifetime() {
    let mut object = fixture_object();
    object.methods.push(SourceMethod {
        name: "state".into(), sdk_exposed: false, args: vec![],
        rust_return_type: "StateFlow<String>".into(), is_async: true, returns_owned_future: true,
        cfg_attrs: vec![], doc_lines: vec![],
        protocol: MethodProtocol::Watch(WatchProtocol {
            snapshot_type: Some("String".into()), item_type: "String".into(),
            stream: WatchStreamProtocol::JsonState { fallible: false },
        }),
    });
    let errors = HashMap::new();
    let mut source = format!("{}\n{}\n{}\nasync fn invoke(object: std::sync::Arc<std::sync::Mutex<Subject>>, request: operit_link::CoreCallRequest) -> Result<operit_link::CoreValue, operit_link::CoreLinkError> {{\n{}\n}}\n",
        include_str!("owned_dispatch_fixture.rs.txt"),
        render_owned_call_dispatch(&object, &errors),
        render_object_sync_call_dispatch(&object, &errors),
        render_constructed_dispatch(&object, DispatchMode::Call));
    source.push_str(&render_owned_watch_dispatch(&object, true));
    source.push_str(&render_owned_watch_dispatch(&object, false));
    let temp = std::env::temp_dir().canonicalize().unwrap();
    let directory = temp.join(format!("operit-owned-dispatch-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    let fixture = directory.join("fixture.rs");
    let executable = directory.join(format!("fixture{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&fixture, source).unwrap();
    let compiled = Command::new("rustc")
        .args(["--edition=2021", "--test", "-Awarnings"])
        .arg(&fixture)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let tested = Command::new(&executable).output().unwrap();
    assert!(
        tested.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&tested.stdout),
        String::from_utf8_lossy(&tested.stderr)
    );
    let resolved = directory.canonicalize().unwrap();
    assert_eq!(resolved.parent(), Some(temp.as_path()));
    std::fs::remove_dir_all(resolved).unwrap();
}
