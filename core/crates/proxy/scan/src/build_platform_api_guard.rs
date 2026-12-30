use quote::ToTokens;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::visit::Visit;
use syn::{
    Attribute, ExprBlock, ExprMethodCall, ExprPath, ImplItemFn, ItemConst, ItemExternCrate,
    ItemFn, ItemImpl, ItemMod, ItemStatic, ItemUse, Lit, Meta, Path as SynPath, Token,
    TraitItemFn, TypePath, UseTree,
};

use super::SourceRoot;

/// Rejects direct platform APIs from Wasm builds and audits them for native builds.
pub(crate) fn enforce_host_platform_boundaries(source_roots: &[SourceRoot], target_arch: &str) {
    let mut violations = BTreeSet::new();
    for source_root in source_roots {
        collect_source_violations(source_root, source_root.as_path(), &mut violations, target_arch == "wasm32");
    }
    if violations.is_empty() {
        return;
    }
    let messages = violations
        .iter()
        .map(PlatformApiViolation::message)
        .collect::<Vec<_>>()
        .join("\n");
    if target_arch == "wasm32" {
        panic!(
            "Host platform boundary violations detected:\n{}\nUse the corresponding operit_host_api Host abstraction instead.",
            messages
        );
    }
    for violation in &violations {
        println!("cargo:warning={}", violation.message());
    }
}

/// Recursively parses one crate source directory and records restricted platform API usage.
fn collect_source_violations(
    source_root: &SourceRoot,
    directory: &Path,
    violations: &mut BTreeSet<PlatformApiViolation>,
    wasm: bool,
) {
    let mut source_files = Vec::new();
    collect_source_files(directory, &mut source_files);
    let test_sources = collect_test_source_files(&source_files);
    for path in source_files {
        if test_sources.contains(&path) {
            continue;
        }
        collect_file_violations(source_root, &path, violations, wasm);
    }
}

/// Recursively collects Rust source files for one crate without inspecting their contents.
fn collect_source_files(directory: &Path, source_files: &mut Vec<PathBuf>) {
    let entries = fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("read source directory {}: {error}", directory.display()));
    for entry in entries {
        let entry = entry.unwrap_or_else(|error| panic!("read source entry: {error}"));
        let path = entry.path();
        if path.is_dir() {
            collect_source_files(&path, source_files);
            continue;
        }
        if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
            continue;
        }
        source_files.push(path);
    }
}

/// Follow excluded module trees without excluding files also imported by active modules.
fn collect_test_source_files(source_files: &[PathBuf]) -> BTreeSet<PathBuf> {
    let mut test_sources = BTreeSet::new();
    let mut parents = std::collections::BTreeMap::<PathBuf, Vec<&PathBuf>>::new();
    for source_path in source_files {
        let content = fs::read_to_string(source_path)
            .unwrap_or_else(|error| panic!("read source file {}: {error}", source_path.display()));
        let file = syn::parse_file(&content)
            .unwrap_or_else(|error| panic!("parse source file {}: {error}", source_path.display()));
        for item in file.items {
            let syn::Item::Mod(module) = item else {
                continue;
            };
            if module.content.is_some() {
                continue;
            }
            if let Some(path) = external_module_source_path(source_path, &module) {
                if is_excluded_from_wasm(&module.attrs) {
                    test_sources.insert(path);
                } else {
                    parents.entry(path).or_default().push(source_path);
                }
            }
        }
    }
    test_sources.retain(|path| !parents.contains_key(path));
    loop {
        let before = test_sources.len();
        for (path, importers) in &parents {
            if importers.iter().all(|parent| test_sources.contains(*parent)) {
                test_sources.insert(path.clone());
            }
        }
        if before == test_sources.len() {
            return test_sources;
        }
    }
}

/// Resolve explicit paths relative to the declaring file and ordinary child modules by name.
fn external_module_source_path(source_path: &Path, module: &ItemMod) -> Option<PathBuf> {
    let parent = source_path.parent()?;
    for attribute in &module.attrs {
        if !attribute.path().is_ident("path") {
            continue;
        }
        let Meta::NameValue(value) = &attribute.meta else {
            continue;
        };
        let syn::Expr::Lit(expression) = &value.value else {
            continue;
        };
        let Lit::Str(path) = &expression.lit else {
            continue;
        };
        return Some(parent.join(path.value()));
    }
    let directory = match source_path.file_stem()?.to_str()? {
        "lib" | "main" | "mod" => parent.to_path_buf(),
        stem => parent.join(stem),
    };
    let module_name = module.ident.to_string();
    let direct_file = directory.join(format!("{module_name}.rs"));
    if direct_file.is_file() {
        return Some(direct_file);
    }
    Some(directory.join(module_name).join("mod.rs"))
}

/// Parses one Rust source file and records its restricted platform API usage.
fn collect_file_violations(
    source_root: &SourceRoot,
    path: &Path,
    violations: &mut BTreeSet<PlatformApiViolation>,
    wasm: bool,
) {
    let content = fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read source file {}: {error}", path.display()));
    let file = syn::parse_file(&content)
        .unwrap_or_else(|error| panic!("parse source file {}: {error}", path.display()));
    let mut visitor = PlatformApiVisitor::new(source_root, path, violations);
    if wasm { visitor.mutex_budget = store_mutex_budget(source_root, path); }
    visitor.visit_file(&file);
}

/// Temporary Wasm release exceptions for the five synchronous persistence owners.
/// Count unqualified Mutex type and constructor paths, excluding test modules via
/// the normal visitor. Only one unaliased std::sync::Mutex import is eligible.
/// All other imports, qualified paths and blocking calls keep their normal checks.
/// Native audits still report the original violation. This is a syntactic limit,
/// not a proof of runtime safety or a count of lock acquisitions. The owner notes
/// describe the invariants to preserve when deleting each entry. Never increase
/// these limits to accommodate new code. Remove the mechanism with the last entry.
fn store_mutex_budget(root: &SourceRoot, path: &Path) -> Option<usize> {
    if root.crate_name != "operit_store" || path.parent()? != root.as_path()
        || !root.as_path().ends_with("persistence/store/src") { return None; }
    match path.file_name()?.to_str()? {
        "NetworkControlStore.rs" => Some(4),
        "PreferencesDataStore.rs" => Some(1),
        "PreferencesEncryption.rs" => Some(2),
        "SqliteStore.rs" => Some(2),
        "SyncOperationStore.rs" => Some(5),
        _ => None,
    }
}

/// Traverses one source file and reports forbidden platform APIs.
struct PlatformApiVisitor<'a> {
    source_root: &'a SourceRoot,
    path: &'a Path,
    violations: &'a mut BTreeSet<PlatformApiViolation>,
    mutex_budget: Option<usize>,
    mutex_import_seen: bool,
}

impl<'a> PlatformApiVisitor<'a> {
    /// Creates a visitor bound to one source file.
    fn new(
        source_root: &'a SourceRoot,
        path: &'a Path,
        violations: &'a mut BTreeSet<PlatformApiViolation>,
    ) -> Self {
        Self {
            source_root,
            path,
            violations,
            mutex_budget: None,
            mutex_import_seen: false,
        }
    }

    /// Records one platform-boundary violation with crate and source location context.
    fn report(&mut self, api: &str) {
        self.violations.insert(PlatformApiViolation {
            crate_name: self.source_root.crate_name.clone(),
            path: self.path.to_path_buf(),
            api: api.to_string(),
        });
    }
}

/// Identifies one unique restricted platform API use in a source file.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct PlatformApiViolation {
    crate_name: String,
    path: PathBuf,
    api: String,
}

impl PlatformApiViolation {
    /// Formats the violation for the Cargo build failure message.
    fn message(&self) -> String {
        format!(
            "{}: {} uses forbidden {}",
            self.crate_name,
            self.path.display(),
            self.api
        )
    }
}

impl<'ast> Visit<'ast> for PlatformApiVisitor<'_> {
    /// Keep new direct uses of the exempt import subject to the Wasm build failure.
    fn visit_path(&mut self, path: &'ast SynPath) {
        if path.segments.first().is_some_and(|segment| segment.ident == "Mutex") {
            match self.mutex_budget {
                Some(0) => self.report("additional blocking synchronization primitive"),
                Some(remaining) => self.mutex_budget = Some(remaining - 1),
                None => {}
            }
        }
        syn::visit::visit_path(self, path);
    }

    /// Rejects imports that introduce direct file, network, clock, or thread APIs.
    fn visit_item_use(&mut self, item_use: &ItemUse) {
        if is_excluded_from_wasm(&item_use.attrs) {
            return;
        }
        let mut segments = Vec::new();
        collect_use_tree_violations(&item_use.tree, &mut segments, self);
        syn::visit::visit_item_use(self, item_use);
    }

    /// Skips native-only and test-only expression blocks inside shared functions.
    fn visit_expr_block(&mut self, expression: &ExprBlock) {
        if is_excluded_from_wasm(&expression.attrs) {
            return;
        }
        syn::visit::visit_expr_block(self, expression);
    }

    /// Rejects direct fully qualified platform API paths.
    fn visit_expr_path(&mut self, expression: &ExprPath) {
        if let Some(api) = prohibited_path_api(&expression.path) {
            self.report(api);
        }
        syn::visit::visit_expr_path(self, expression);
    }

    /// Rejects methods whose names identify thread-blocking operations.
    fn visit_expr_method_call(&mut self, expression: &ExprMethodCall) {
        if is_excluded_from_wasm(&expression.attrs) {
            return;
        }
        if let Some(api) = prohibited_blocking_method(&expression.method.to_string()) {
            self.report(api);
        }
        syn::visit::visit_expr_method_call(self, expression);
    }

    /// Rejects restricted platform types used through fully qualified paths.
    fn visit_type_path(&mut self, type_path: &TypePath) {
        if let Some(api) = prohibited_path_api(&type_path.path) {
            self.report(api);
        }
        syn::visit::visit_type_path(self, type_path);
    }

    /// Rejects an aliased `std` extern crate because it can bypass import checks.
    fn visit_item_extern_crate(&mut self, item: &ItemExternCrate) {
        if item.ident == "std" {
            self.report("std extern crate alias");
        }
        syn::visit::visit_item_extern_crate(self, item);
    }

    /// Skips test-only module bodies because the restriction applies to production runtime code.
    fn visit_item_mod(&mut self, item: &ItemMod) {
        if is_excluded_from_wasm(&item.attrs) {
            return;
        }
        syn::visit::visit_item_mod(self, item);
    }

    /// Skips function bodies that cannot be selected for the Wasm target.
    fn visit_item_fn(&mut self, item: &ItemFn) {
        if is_excluded_from_wasm(&item.attrs) {
            return;
        }
        syn::visit::visit_item_fn(self, item);
    }

    /// Skips entire implementation blocks excluded from the production Wasm target.
    fn visit_item_impl(&mut self, item: &ItemImpl) {
        if is_excluded_from_wasm(&item.attrs) {
            return;
        }
        syn::visit::visit_item_impl(self, item);
    }

    /// Skips associated function bodies that cannot be selected for the Wasm target.
    fn visit_impl_item_fn(&mut self, item: &ImplItemFn) {
        if is_excluded_from_wasm(&item.attrs) {
            return;
        }
        syn::visit::visit_impl_item_fn(self, item);
    }

    /// Skips trait default bodies that cannot be selected for the Wasm target.
    fn visit_trait_item_fn(&mut self, item: &TraitItemFn) {
        if is_excluded_from_wasm(&item.attrs) {
            return;
        }
        syn::visit::visit_trait_item_fn(self, item);
    }

    /// Skips constants that cannot be selected for the Wasm target.
    fn visit_item_const(&mut self, item: &ItemConst) {
        if is_excluded_from_wasm(&item.attrs) {
            return;
        }
        syn::visit::visit_item_const(self, item);
    }

    /// Skips statics that cannot be selected for the Wasm target.
    fn visit_item_static(&mut self, item: &ItemStatic) {
        if is_excluded_from_wasm(&item.attrs) {
            return;
        }
        syn::visit::visit_item_static(self, item);
    }
}

/// Walks a use tree while preserving its fully qualified import path.
fn collect_use_tree_violations(
    tree: &UseTree,
    segments: &mut Vec<String>,
    visitor: &mut PlatformApiVisitor<'_>,
) {
    match tree {
        UseTree::Path(path) => {
            segments.push(path.ident.to_string());
            collect_use_tree_violations(&path.tree, segments, visitor);
            segments.pop();
        }
        UseTree::Name(name) => {
            if visitor.mutex_budget.is_some() && !visitor.mutex_import_seen
                && segments.as_slice() == ["std", "sync"] && name.ident == "Mutex" {
                visitor.mutex_import_seen = true;
                println!("cargo:warning=Temporary Wasm Mutex exception in {} (blocking risk remains)", visitor.path.display());
                return;
            }
            segments.push(name.ident.to_string());
            report_prohibited_import(segments, visitor);
            segments.pop();
        }
        UseTree::Rename(rename) => {
            segments.push(rename.ident.to_string());
            report_prohibited_import(segments, visitor);
            segments.pop();
        }
        UseTree::Glob(_) => report_prohibited_import(segments, visitor),
        UseTree::Group(group) => {
            for child in &group.items {
                collect_use_tree_violations(child, segments, visitor);
            }
        }
    }
}

/// Reports a restricted API imported through a fully qualified use-tree path.
fn report_prohibited_import(segments: &[String], visitor: &mut PlatformApiVisitor<'_>) {
    if let Some(api) = prohibited_segments_api(segments) {
        visitor.report(api);
    }
}

/// Identifies whether a fully qualified `syn::Path` selects a restricted API.
fn prohibited_path_api(path: &SynPath) -> Option<&'static str> {
    let segments = path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect::<Vec<_>>();
    prohibited_segments_api(&segments)
}

/// Identifies restricted platform file, network, clock, thread, and timer API paths.
fn prohibited_segments_api(segments: &[String]) -> Option<&'static str> {
    let platform_api = match segments {
        [std, fs, ..] if std == "std" && fs == "fs" => Some("std::fs"),
        [std, net, ..] if std == "std" && net == "net" => Some("std::net"),
        [std, thread, ..] if std == "std" && thread == "thread" => Some("std::thread"),
        [std, process, api, ..] if std == "std" && process == "process"
            && matches!(api.as_str(), "Command" | "Child") => Some("std::process subprocess API"),
        [std, sync, primitive, ..] if std == "std" && sync == "sync"
            && matches!(primitive.as_str(), "Mutex" | "RwLock" | "Condvar" | "Barrier") => Some("blocking synchronization primitive"),
        [parking_lot, primitive, ..] if parking_lot == "parking_lot"
            && matches!(primitive.as_str(), "Mutex" | "RwLock" | "Condvar" | "Barrier") => Some("blocking synchronization primitive"),
        [std, time, clock, ..]
            if std == "std"
                && time == "time"
                && matches!(clock.as_str(), "Instant" | "SystemTime") =>
        {
            Some("std::time clock")
        }
        [std, time] if std == "std" && time == "time" => Some("std::time module alias"),
        [reqwest, blocking, ..] if reqwest == "reqwest" && blocking == "blocking" => {
            Some("reqwest::blocking")
        }
        [tokio, time, ..] if tokio == "tokio" && time == "time" => Some("tokio::time"),
        [tokio, task, method, ..] if tokio == "tokio" && task == "task"
            && matches!(method.as_str(), "block_in_place" | "spawn_blocking") => Some("tokio::task blocking API"),
        [std, sync, mpsc, ..] if std == "std" && sync == "sync" && mpsc == "mpsc"
            => Some("std::sync::mpsc blocking channel"),
        [channel, ..] if channel == "crossbeam_channel" => Some("crossbeam blocking channel"),
        [crossbeam, channel, ..] if crossbeam == "crossbeam" && channel == "channel"
            => Some("crossbeam blocking channel"),
        [.., owner, method] if matches!((owner.as_str(), method.as_str()),
            ("Condvar" | "Barrier", "wait") | ("JoinHandle", "join")
            | ("SyncSender", "send") | ("Child", "wait" | "wait_with_output"))
            => Some("blocking wait"),
        _ => None,
    };
    platform_api.or_else(|| prohibited_blocking_method(segments.last()?.as_str()))
}

/// Recognizes unambiguous blocking method names without banning async wait or recv methods.
fn prohibited_blocking_method(method: &str) -> Option<&'static str> {
    match method {
        "wait_timeout" | "wait_timeout_while" | "wait_while" => Some("Condvar wait"),
        "runNetworkTask" => Some("blocking network executor API"),
        "block_on" | "block_in_place" | "spawn_blocking" => Some("blocking executor API"),
        "blocking_recv" | "blocking_recv_many" | "blocking_send" | "recv_timeout" | "recv_deadline" => {
            Some("blocking channel operation")
        }
        "blocking_lock" | "blocking_lock_owned" | "blocking_read" | "blocking_write"
        | "lock_blocking" | "read_blocking" | "write_blocking"
        | "acquire_blocking" => Some("blocking lock acquisition"),
        "wait_with_output" => Some("blocking subprocess wait"),
        _ => None,
    }
}

/// Reports whether an item's cfg attributes exclude the wasm32-unknown-unknown target.
fn is_excluded_from_wasm(attributes: &[Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && attribute
                .parse_args::<Meta>()
                .is_ok_and(|condition| cfg_condition_excludes_wasm(&condition))
    })
}

/// Evaluates whether a cfg condition is false for wasm32-unknown-unknown.
fn cfg_condition_excludes_wasm(condition: &Meta) -> bool {
    match condition {
        Meta::Path(path) => path.is_ident("test"),
        Meta::NameValue(value) if value.path.is_ident("target_arch") => {
            value.value.to_token_stream().to_string() != "\"wasm32\""
        }
        Meta::List(list) if list.path.is_ident("not") => {
            parse_cfg_conditions(list).is_some_and(|conditions| {
                conditions.len() == 1 && !cfg_condition_excludes_wasm(&conditions[0])
            })
        }
        Meta::List(list) if list.path.is_ident("all") => parse_cfg_conditions(list)
            .is_some_and(|conditions| conditions.iter().any(cfg_condition_excludes_wasm)),
        Meta::List(list) if list.path.is_ident("any") => parse_cfg_conditions(list)
            .is_some_and(|conditions| conditions.iter().all(cfg_condition_excludes_wasm)),
        _ => false,
    }
}

/// Parses nested cfg predicate arguments from one cfg combinator.
fn parse_cfg_conditions(list: &syn::MetaList) -> Option<Vec<Meta>> {
    Punctuated::<Meta, Token![,]>::parse_terminated
        .parse2(list.tokens.clone())
        .ok()
        .map(|conditions| conditions.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Scans parsed fixture code using the production platform-boundary visitor.
    fn violations(source: &str) -> Vec<String> {
        let source_root = SourceRoot::new(PathBuf::from("fixture"), "fixture");
        let mut result = BTreeSet::new();
        PlatformApiVisitor::new(&source_root, Path::new("fixture.rs"), &mut result)
            .visit_file(&syn::parse_file(source).unwrap());
        result.into_iter().map(|violation| violation.api).collect()
    }

    /// The temporary release exception must not exempt another file, primitive or Host API.
    #[test]
    fn wasm_store_exception_is_limited_to_existing_mutex_paths() {
        let root = SourceRoot::new(PathBuf::from("persistence/store/src"), "operit_store");
        let scan = |name: &str, source: &str| {
            let path = root.as_path().join(name);
            let mut result = BTreeSet::new();
            let mut visitor = PlatformApiVisitor::new(&root, &path, &mut result);
            visitor.mutex_budget = store_mutex_budget(&root, &path);
            visitor.visit_file(&syn::parse_file(source).unwrap());
            result.len()
        };
        let store = "PreferencesDataStore.rs";
        let allowed = "use std::sync::{Arc, Mutex}; struct File { transaction: Mutex<()> }";
        assert_eq!(scan(store, allowed), 0);
        assert_eq!(scan("other/PreferencesDataStore.rs", allowed), 1);
        assert_eq!(scan("Other.rs", allowed), 1);
        assert_eq!(scan(store, &format!("{allowed} type Extra = Mutex<()>;")), 1);
        assert_eq!(scan(store, "use std::sync::{Mutex, RwLock}; use std::fs;"), 2);
        assert_eq!(scan(store, "use std::sync::Mutex as Other;"), 1);
        assert_eq!(scan(store, "type Extra = std::sync::Mutex<()>;"), 1);
    }

    /// A nested test import is excluded unless production also references that file.
    #[test]
    fn nested_test_modules_preserve_shared_sources() {
        let root = std::env::temp_dir().join(format!("operit-module-scan-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let source = root.join("lib.rs");
        let tests = root.join("suite.rs");
        let child = root.join("child.rs");
        let shared = root.join("shared.rs");
        fs::write(&source, "#[cfg(test)] mod suite; mod shared;").unwrap();
        fs::write(&tests, r#"#[path="child.rs"] mod child; #[path="shared.rs"] mod shared;"#).unwrap();
        fs::write(&child, "use std::sync::Mutex;").unwrap();
        fs::write(&shared, "use std::sync::Mutex;").unwrap();
        let excluded = collect_test_source_files(&[child.clone(), tests.clone(), shared, source]);
        fs::remove_dir_all(root).unwrap();
        assert_eq!(excluded, BTreeSet::from([tests, child]));
    }

    /// Excludes test-only and native-only implementation blocks.
    #[test]
    fn excluded_implementations_do_not_violate_production_boundaries() {
        assert!(violations(
            r#"
            #[cfg(test)]
            impl TestStorage { fn read() { std::fs::read("fixture"); } }
            #[cfg(test)]
            impl Storage for TestStorage {
                fn flush() { std::fs::OpenOptions::new(); }
            }
            #[cfg(not(target_arch = "wasm32"))]
            impl NativeStorage { fn read() { std::fs::read("file"); } }
        "#
        )
        .is_empty());
    }

    /// Ignores excluded clock branches while still auditing the active Wasm branch.
    #[test]
    fn conditional_expression_blocks_preserve_platform_boundaries() {
        assert!(violations(
            r#"
            fn now() {
                #[cfg(not(target_arch = "wasm32"))]
                { let _ = std::time::SystemTime::now(); }
                #[cfg(test)]
                { tokio::time::sleep(std::time::Duration::from_secs(1)); }
            }
        "#
        )
        .is_empty());
        assert_eq!(
            violations(
                r#"
            fn now() {
                #[cfg(not(target_arch = "wasm32"))]
                { std::fs::read("native"); }
                #[cfg(target_arch = "wasm32")]
                { let _ = std::time::Instant::now(); }
            }
        "#
            ),
            vec!["std::time clock"]
        );
    }

    /// Keeps rejecting filesystem APIs inside production implementation blocks.
    #[test]
    fn production_implementations_still_reject_platform_apis() {
        assert_eq!(
            violations(
                r#"
            impl Storage for ProductionStorage {
                fn flush() { std::fs::OpenOptions::new(); }
            }
        "#
            ),
            vec!["std::fs"]
        );
        assert_eq!(
            violations(
                r#"
            #[cfg(not(test))]
            impl ProductionStorage { fn read() { std::fs::read("fixture"); } }
        "#
            ),
            vec!["std::fs"]
        );
    }

    /// Retains attribute handling for individual methods within a production impl.
    #[test]
    fn test_only_methods_do_not_hide_live_methods() {
        assert_eq!(
            violations(
                r#"
            impl Storage {
                #[cfg(test)]
                fn fixture() { std::fs::read("fixture"); }
                fn connect() { std::net::TcpStream::connect("localhost:1"); }
            }
        "#
            ),
            vec!["std::net"]
        );
    }

    /// Rejects both Rust spellings of timed waits in production code.
    #[test]
    fn timed_condvar_waits_are_restricted() {
        for expression in [
            "changed.wait_timeout(state, timeout)",
            "changed.wait_timeout_while(state, timeout, ready)",
            "Condvar::wait_timeout(&changed, state, timeout)",
        ] {
            assert_eq!(violations(&format!("fn block() {{ {expression}; }}")), vec!["Condvar wait"]);
        }
        assert_eq!(
            violations("use std::sync::{Condvar as Signal, Mutex};"),
            vec!["blocking synchronization primitive"],
        );
        assert!(violations("#[cfg(test)] fn fixture() { changed.wait_timeout(state, timeout); }").is_empty());
    }

    /// Rejects synchronous locks through imports, aliases and qualified types while allowing async locks.
    #[test]
    fn synchronous_locks_use_the_existing_host_boundary_gate() {
        for source in [
            "use std::sync::{Mutex as Lock, RwLock};",
            "use parking_lot::{Mutex, RwLock as Lock};",
            "struct State { lock: std::sync::Mutex<u8> }",
            "fn state() { parking_lot::RwLock::new(0); }",
        ] {
            assert_eq!(violations(source), vec!["blocking synchronization primitive"], "{source}");
        }
        assert!(violations("use tokio::sync::{Mutex, RwLock}; async fn run() { lock.lock().await; }").is_empty());
        assert!(violations("#[cfg(test)] mod tests { use std::sync::{Mutex, RwLock}; }").is_empty());
    }

    /// Keeps cooperative channel and task waits valid while rejecting synchronous equivalents.
    #[test]
    fn synchronous_executor_and_channel_operations_are_restricted() {
        assert!(violations(r#"
            use tokio::sync::mpsc;
            async fn run() {
                let (_, mut receiver) = mpsc::channel::<u8>(1);
                receiver.recv().await;
                task.wait().await;
            }
        "#).is_empty());
        assert_eq!(
            violations(r#"
                use std::{sync::mpsc as inbox};
                async fn run() {
                    let (_, receiver) = inbox::sync_channel::<u8>(1);
                    receiver.recv();
                }
            "#),
            vec!["std::sync::mpsc blocking channel"],
        );
        assert_eq!(
            violations("fn run() { channel.blocking_send(message); runtime.block_on(work()); }"),
            vec!["blocking channel operation", "blocking executor API"],
        );
    }

    /// Detects qualified blocking calls and renamed imports through the same path rules.
    #[test]
    fn qualified_blocking_apis_are_restricted() {
        assert_eq!(
            violations(r#"
                use std::process::Command as Process;
                use tokio::task::spawn_blocking as run_blocking;
                fn receive() { std::sync::mpsc::Receiver::recv(&channel); }
            "#),
            vec!["std::process subprocess API", "std::sync::mpsc blocking channel", "tokio::task blocking API"],
        );
    }
}
