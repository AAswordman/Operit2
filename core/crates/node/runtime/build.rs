use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use syn::{Expr, ImplItem, Item, Lit, Meta, ReturnType, Type};

type RouteDeclaration = (String, String, String, String, String, String, String, String, String, bool, bool, String);

#[path = "build_support/peer_protocol.rs"]
mod peer_protocol;

/// Scans every runtime source file for route annotations and writes server-owned route lookup code.
fn main() {
    if std::env::var_os("CARGO_FEATURE_ROUTE_CATALOG").is_none() {
        return;
    }
    let manifest_dir = PathBuf::from(
        std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR must be available"),
    );
    let runtime_root = manifest_dir.join("../../runtime/application/src");
    println!("cargo:rerun-if-changed={}", runtime_root.display());
    let mut declarations = BTreeSet::new();
    let mut signatures = BTreeSet::new();
    scan_source_tree(&runtime_root, &runtime_root, &mut declarations, &mut signatures);
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR must be available"));
    peer_protocol::generate(&manifest_dir, &out_dir, &route_contract(&declarations, &signatures));
    fs::write(
        out_dir.join("generated_route_catalog.rs"),
        render_route_catalog(&declarations),
    )
    .expect("write generated route catalog");
    if std::env::var_os("CARGO_FEATURE_FULL").is_some() {
        fs::write(
            out_dir.join("generated_space_dispatch.rs"),
            render_space_dispatch(&declarations),
        )
        .expect("write generated Space business dispatch");
    }
}

/// Recursively scans runtime Rust files for route declarations.
fn scan_source_tree(
    runtime_root: &Path,
    path: &Path,
    declarations: &mut BTreeSet<RouteDeclaration>,
    signatures: &mut BTreeSet<String>,
) {
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let entry_path = entry.path();
        if entry_path.is_dir() {
            scan_source_tree(runtime_root, &entry_path, declarations, signatures);
            continue;
        }
        if entry_path.extension().and_then(|value| value.to_str()) != Some("rs") {
            continue;
        }
        let content = fs::read_to_string(&entry_path)
            .unwrap_or_else(|error| panic!("read route source {}: {error}", entry_path.display()))
            .replace("\r\n", "\n");
        let syntax = syn::parse_file(&content)
            .unwrap_or_else(|error| panic!("parse route source {}: {error}", entry_path.display()));
        collect_routes(runtime_root, &entry_path, syntax, declarations, signatures);
    }
}

/// Collects only explicitly annotated route contracts, excluding method bodies.
fn collect_routes(
    runtime_root: &Path,
    source_path: &Path,
    syntax: syn::File,
    declarations: &mut BTreeSet<RouteDeclaration>,
    signatures: &mut BTreeSet<String>,
) {
    for item in syntax.items {
        let Item::Impl(item_impl) = item else {
            continue;
        };
        let node_service = item_impl.items.iter().any(|item| matches!(item,
            ImplItem::Fn(method) if route_is_node(&method.attrs)));
        let factory = item_impl.items.iter().filter(|_| node_service).find_map(|item| {
            let ImplItem::Fn(method) = item else { return None };
            if method.sig.ident != "getInstance" { return None }
            let target = generated_target_type(runtime_root, source_path, &item_impl.self_ty);
            Some(match method.sig.inputs.len() {
                0 => format!("{target}::getInstance()"),
                1 => {
                    let syn::FnArg::Typed(argument) = &method.sig.inputs[0] else {
                        panic!("Service getInstance must be an associated factory");
                    };
                    let Type::Reference(reference) = argument.ty.as_ref() else {
                        panic!("Service factory context must borrow HostManager");
                    };
                    let Type::Path(path) = reference.elem.as_ref() else {
                        panic!("Service factory context must borrow HostManager");
                    };
                    assert!(path.path.segments.last().is_some_and(|segment| segment.ident == "HostManager"),
                        "Service factory context must borrow HostManager");
                    format!("{target}::getInstance(&core.toolPkgRouteHost().getContext())")
                }
                _ => panic!("Service getInstance must accept no arguments or a HostManager reference"),
            })
        });
        for impl_item in item_impl.items {
            let ImplItem::Fn(function) = impl_item else {
                continue;
            };
            let Some(binding) = route_binding(&function.attrs) else {
                continue;
            };
            let mut signature = function.sig.clone();
            let owned_output = owned_future_output(&signature.output).cloned();
            if let Some(output) = &owned_output {
                signature.asyncness = Some(Default::default());
                signature.output = syn::parse_quote!(-> #output);
            }
            let targetType =
                generated_target_type(runtime_root, source_path, &item_impl.self_ty);
            let chat_core = targetType == "operit_runtime::services::ChatServiceCore::ChatServiceCore";
            signatures.insert(format!("{targetType}:{}", quote::quote!(#signature)));
            let reverseItem = function.sig.inputs.iter().find_map(|argument| {
                let syn::FnArg::Typed(argument) = argument else { return None };
                let Type::Path(path) = argument.ty.as_ref() else { return None };
                let segment = path.path.segments.last()?;
                if segment.ident != "ReverseStream" { return None; }
                let syn::PathArguments::AngleBracketed(args) = &segment.arguments else { return None };
                let syn::GenericArgument::Type(ty) = args.args.first()? else { return None };
                Some(quote::quote!(#ty).to_string())
            }).unwrap_or_default();
            let event_stream = function.attrs.iter().any(|attribute| attribute.path().segments.last()
                .is_some_and(|segment| segment.ident == "operit_core_route") && attribute.parse_args_with(
                    syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated)
                    .is_ok_and(|args| args.iter().any(|arg| matches!(arg, Meta::Path(path) if path.is_ident("stream")))));
            let routeKind = if !reverseItem.is_empty() { "push".to_string() }
                else if event_stream { "event".to_string() } else { route_kind(&function.sig.output) };
            let (permissionScope, permissionCapability) = route_permission(&function.attrs)
                .unwrap_or_else(|| ("Caller".to_string(), String::new()));
            let lifecycle = route_lifecycle(&function.attrs);
            declarations.insert((
                function.sig.ident.to_string(),
                binding,
                targetType,
                routeKind,
                lifecycle,
                permissionScope,
                permissionCapability,
                route_creation(&function.attrs),
                reverseItem,
                owned_output.is_some(),
                route_is_node(&function.attrs),
                if route_is_node(&function.attrs) && !chat_core {
                    factory.clone().expect("Node-addressed services must declare getInstance")
                } else { "core".to_string() },
            ));
        }
    }
}

/// Encodes sorted route data independently of generated dispatch source text.
fn route_contract(declarations: &BTreeSet<RouteDeclaration>, signatures: &BTreeSet<String>) -> String {
    assert!(!declarations.is_empty(), "Protocol fingerprint must cover annotated routes");
    let wire = declarations.iter().map(|(a,b,c,d,e,f,g,h,i,_,node,_)| (a,b,c,d,e,f,g,h,i,node)).collect::<BTreeSet<_>>();
    serde_json::to_string(&(wire, signatures)).expect("encode route contract")
}

/// Reads the explicit future ownership contract without including dispatch mechanics in the wire identity.
fn owned_future_output(output: &ReturnType) -> Option<&Type> {
    let ReturnType::Type(_, ty) = output else { return None; };
    let Type::ImplTrait(future) = ty.as_ref() else { return None; };
    if !future.bounds.iter().any(|bound| matches!(bound,
        syn::TypeParamBound::Lifetime(lifetime) if lifetime.ident == "static")) { return None; }
    for bound in &future.bounds {
        let syn::TypeParamBound::Trait(bound) = bound else { continue; };
        let segment = bound.path.segments.last()?;
        if segment.ident != "Future" { continue; }
        let syn::PathArguments::AngleBracketed(args) = &segment.arguments else { continue; };
        for argument in &args.args {
            if let syn::GenericArgument::AssocType(output) = argument {
                if output.ident == "Output" { return Some(&output.ty); }
            }
        }
    }
    None
}

/// Builds the stable fully-qualified runtime type name for one annotated impl.
fn generated_target_type(runtime_root: &Path, source_path: &Path, self_ty: &syn::Type) -> String {
    let relative = source_path
        .strip_prefix(runtime_root)
        .expect("route source must be inside runtime root");
    let mut modules = vec!["operit_runtime".to_string()];
    if relative != Path::new("lib.rs") {
        modules.extend(
            relative
                .with_extension("")
                .components()
                .map(|component| component.as_os_str().to_string_lossy().to_string()),
        );
    }
    let self_name = match self_ty {
        syn::Type::Path(path) => path
            .path
            .segments
            .last()
            .expect("route impl type must have a final segment")
            .ident
            .to_string(),
        _ => panic!("route impl type must be a path"),
    };
    modules.push(self_name);
    modules.join("::")
}

/// Extracts the capability required when a route creates its binding.
fn route_creation(attributes: &[syn::Attribute]) -> String {
    for attribute in attributes {
        if !attribute.path().segments.last().is_some_and(|part| part.ident == "operit_core_route") { continue; }
        let Ok(arguments) = attribute.parse_args_with(syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated) else { continue; };
        for argument in arguments {
            if let Meta::NameValue(value) = argument {
                if value.path.is_ident("create_binding") {
                    if let Expr::Lit(value) = value.value {
                        if let Lit::Str(value) = value.lit { return value.value(); }
                    }
                }
            }
        }
    }
    String::new()
}

/// Identifies explicitly node-addressed business routes without allocating bindings.
fn route_is_node(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().filter(|a| a.path().segments.last().is_some_and(|s| s.ident == "operit_core_route"))
        .any(|a| a.parse_args_with(syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated)
            .is_ok_and(|args| args.iter().any(|arg| matches!(arg, Meta::NameValue(v) if v.path.is_ident("target")))))
}

/// Extracts the binding argument from one route annotation.
fn route_binding(attributes: &[syn::Attribute]) -> Option<String> {
    let attribute = attributes.iter().find(|attribute| {
        attribute
            .path()
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "operit_core_route")
    })?;
    let Meta::List(meta_list) = &attribute.meta else {
        return None;
    };
    let arguments = meta_list
        .parse_args_with(
            syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated,
        )
        .ok()?;
    arguments.into_iter().find_map(|argument| {
        let Meta::NameValue(argument) = argument else { return None; };
        let argument_name = argument.path.segments.last()?.ident.to_string();
        if argument_name != "binding" && argument_name != "target" {
            return None;
        }
        let Expr::Path(expression) = argument.value else {
            return None;
        };
        expression
            .path
            .segments
            .last()
            .map(|segment| segment.ident.to_string())
    })
}

/// Extracts the target capability from one explicit route permission metadata value.
fn route_permission(attributes: &[syn::Attribute]) -> Option<(String, String)> {
    let attribute = attributes.iter().find(|attribute| {
        attribute
            .path()
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "operit_core_route")
    })?;
    let Meta::List(meta_list) = &attribute.meta else {
        return None;
    };
    let arguments = meta_list
        .parse_args_with(
            syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated,
        )
        .ok()?;
    arguments.into_iter().find_map(|argument| {
        let Meta::NameValue(argument) = argument else { return None; };
        let argument_name = argument.path.segments.last()?.ident.to_string();
        if argument_name != "permission" {
            return None;
        }
        let Expr::Lit(expression) = argument.value else {
            return None;
        };
        let Lit::Str(permission) = expression.lit else {
            return None;
        };
        let permissionValue = permission.value();
        let (scope, capability) = permissionValue.split_once(':')?;
        if (scope != "caller" && scope != "target") || capability.trim().is_empty() {
            return None;
        }
        let scopeName = match scope {
            "caller" => "Caller",
            "target" => "Target",
            _ => return None,
        };
        Some((scopeName.to_string(), capability.to_string()))
    })
}

/// Identifies whether an annotated method is a value call or a StateFlow watch.
fn route_kind(output: &ReturnType) -> String {
    if return_type_is_state_flow(output) {
        "watch".to_string()
    } else {
        "call".to_string()
    }
}

/// Identifies whether a route declaration participates in route lifecycle dispatch.
fn route_lifecycle(attributes: &[syn::Attribute]) -> String {
    if attributes.iter().any(|attribute| {
        attribute
            .path()
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "before_change_route")
    }) {
        return "BeforeChangeRoute".to_string();
    }
    if attributes.iter().any(|attribute| {
        attribute
            .path()
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "after_change_route")
    }) {
        return "AfterChangeRoute".to_string();
    }
    "Normal".to_string()
}

/// Returns whether a route return type is a StateFlow.
fn return_type_is_state_flow(output: &ReturnType) -> bool {
    let ReturnType::Type(_, ty) = output else {
        return false;
    };
    let Type::Path(path) = ty.as_ref() else {
        return false;
    };
    path.path
        .segments
        .last()
        .is_some_and(|segment| segment.ident == "StateFlow")
}

/// Renders server-owned route lookup functions from annotation declarations.
fn render_route_catalog(
    declarations: &BTreeSet<RouteDeclaration>,
) -> String {
    let mut output = String::new();
    output.push_str("/// Resolves one annotation-generated Space route by its wire route ID.\n");
    output.push_str("pub fn generated_space_route_for_id(routeId: &str, methodName: &str) -> Option<GeneratedSpaceRoute> {\n");
    output.push_str("    match (routeId, methodName) {\n");
    for (method, binding, targetType, _routeKind, lifecycle, permissionScope, permissionCapability, createBindingCapability, _reverseItem, _owned, _node, _factory) in
        declarations
    {
        let routeId = format!("space/{targetType}/{method}");
        output.push_str(&format!(
            "        ({routeId:?}, {method:?}) => Some(GeneratedSpaceRoute {{ routeId: {routeId:?}, methodName: {method:?}, bindingArgument: {binding:?}, targetType: {targetType:?}, permissionScope: GeneratedRoutePermissionSubject::{permissionScope}, permissionCapability: {permissionCapability:?}, lifecycle: GeneratedRouteLifecycle::{lifecycle}, createBindingCapability: {createBindingCapability:?}, nodeAddressed: {_node} }}),\n"
        ));
    }
    output.push_str("        _ => None,\n    }\n}\n\n");
    output.push_str("/// Resolves one internal annotation route without a Proxy object address.\n");
    output.push_str("pub fn generated_space_route_for_method(methodName: &str) -> Option<GeneratedSpaceRoute> {\n");
    output.push_str("    match methodName {\n");
    for (method, binding, targetType, _routeKind, lifecycle, permissionScope, permissionCapability, createBindingCapability, _reverseItem, _owned, _node, _factory) in
        declarations
    {
        let routeId = format!("space/{targetType}/{method}");
        output.push_str(&format!(
            "        {method:?} => Some(GeneratedSpaceRoute {{ routeId: {routeId:?}, methodName: {method:?}, bindingArgument: {binding:?}, targetType: {targetType:?}, permissionScope: GeneratedRoutePermissionSubject::{permissionScope}, permissionCapability: {permissionCapability:?}, lifecycle: GeneratedRouteLifecycle::{lifecycle}, createBindingCapability: {createBindingCapability:?}, nodeAddressed: {_node} }}),\n"
        ));
    }
    output.push_str("        _ => None,\n    }\n}\n\n");
    output.push_str("/// Resolves the generated Space route registered for one lifecycle hook.\n");
    output.push_str("pub fn generated_space_lifecycle_route(lifecycle: GeneratedRouteLifecycle) -> Option<GeneratedSpaceRoute> {\n");
    output.push_str("    match lifecycle {\n");
    for (method, binding, targetType, _routeKind, lifecycle, permissionScope, permissionCapability, createBindingCapability, _reverseItem, _owned, _node, _factory) in
        declarations
    {
        let routeId = format!("space/{targetType}/{method}");
        if lifecycle != "Normal" {
            output.push_str(&format!(
                "        GeneratedRouteLifecycle::{lifecycle} => Some(GeneratedSpaceRoute {{ routeId: {routeId:?}, methodName: {method:?}, bindingArgument: {binding:?}, targetType: {targetType:?}, permissionScope: GeneratedRoutePermissionSubject::{permissionScope}, permissionCapability: {permissionCapability:?}, lifecycle: GeneratedRouteLifecycle::{lifecycle}, createBindingCapability: {createBindingCapability:?}, nodeAddressed: {_node} }}),\n"
            ));
        }
    }
    output.push_str("        GeneratedRouteLifecycle::Normal => None,\n    }\n}\n\n");
    output.push_str(
        "/// Resolves one annotation-generated Space route from a standard Link call request.\n",
    );
    output.push_str("pub fn generated_space_call_route(request: &operit_link::CoreCallRequest) -> Option<GeneratedSpaceRoute> { if request.target == operit_link::CORE_INTERNAL_TARGET { generated_space_route_for_method(&request.methodName) } else { generated_space_route_for_id(&request.target, &request.methodName) } }\n\n");
    output.push_str(
        "/// Resolves one annotation-generated Space route from a standard Link watch request.\n",
    );
    output.push_str("pub fn generated_space_watch_route(request: &operit_link::CoreWatchRequest) -> Option<GeneratedSpaceRoute> { if request.target == operit_link::CORE_INTERNAL_TARGET { generated_space_route_for_method(&request.propertyName) } else { generated_space_route_for_id(&request.target, &request.propertyName) } }\n\n");
    output.push_str("/// Identifies watches whose full value replaces all prior updates.\npub fn generated_space_state_watch(method: &str) -> bool {\n    match method {\n");
    for (method, _, _, kind, ..) in declarations {
        if kind == "watch" { output.push_str(&format!("        {method:?} => true,\n")); }
    }
    output.push_str("        _ => false,\n    }\n}\n\n");
    output.push_str(
        "/// Resolves one annotation-generated Space route from a standard Link push request.\n",
    );
    output.push_str("pub fn generated_space_push_route(request: &operit_link::CorePushRequest) -> Option<GeneratedSpaceRoute> { let route = if request.target == operit_link::CORE_INTERNAL_TARGET { generated_space_route_for_method(&request.methodName) } else { generated_space_route_for_id(&request.target, &request.methodName) }?; match route.methodName {\n");
    for (method, _, _, kind, _, _, _, _, _, _owned, _node, _factory) in declarations {
        if kind == "push" { output.push_str(&format!("{method:?} => Some(route),\n")); }
    }
    output.push_str("_ => None, } }\n\n");
    output
        .push_str("/// Resolves one request using route declarations from runtime annotations.\n");
    output.push_str("fn generated_route_for_request(methodName: &str, args: &operit_link::CoreValue) -> Result<GeneratedCoreRoute, operit_link::CoreLinkError> {\n");
    output.push_str("    match methodName {\n");
    for (method, argument, _, _, _, _, _, _, _, _, node, _factory) in declarations {
        output.push_str(&format!("        {method:?} => resolveRouteArgument(args, {argument:?}, {node}),\n"));
    }
    output.push_str("        _ => Ok(GeneratedCoreRoute::Local),\n    }\n}\n\n");
    output.push_str(
        "/// Resolves one call request using route declarations from runtime annotations.\n",
    );
    output.push_str("pub fn generated_core_call_route(request: &operit_link::CoreCallRequest) -> Result<GeneratedCoreRoute, operit_link::CoreLinkError> { generated_route_for_request(&request.methodName, &request.args) }\n\n");
    output.push_str(
        "/// Resolves one watch request using route declarations from runtime annotations.\n",
    );
    output.push_str("pub fn generated_core_watch_route(request: &operit_link::CoreWatchRequest) -> Result<GeneratedCoreRoute, operit_link::CoreLinkError> { generated_route_for_request(&request.propertyName, &request.args) }\n\n");
    output.push_str(
        "/// Resolves one push request using route declarations from runtime annotations.\n",
    );
    output.push_str("pub fn generated_core_push_route(request: &operit_link::CorePushRequest) -> Result<GeneratedCoreRoute, operit_link::CoreLinkError> { generated_route_for_request(&request.methodName, &request.args) }\n");
    output
}

/// Business execution is separate from the shared wire/permission catalog.
/// Both outputs use the same declarations; metadata-only nodes never link ChatServiceCore.
fn render_space_dispatch(
    declarations: &BTreeSet<RouteDeclaration>,
) -> String {
    let mut output = String::new();
    output.push_str("/// Identifies operations with an explicit owned future contract.\n");
    output.push_str("pub fn generated_space_call_is_owned(method: &str) -> bool { match method {\n");
    for (method, _, _, kind, _, _, _, _, _, owned, node, _factory) in declarations {
        if kind == "call" && *owned { output.push_str(&format!("{method:?} => true,\n")); }
    }
    output.push_str("_ => false } }\n");
    output.push_str("/// Captures an operation without retaining the shared chat runtime.\n");
    output.push_str("pub fn generated_space_capture_call(core: &mut operit_runtime::services::ChatServiceCore::ChatServiceCore, request: operit_link::CoreCallRequest) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<operit_link::CoreValue, operit_link::CoreLinkError>> + 'static>> { match request.methodName.as_str() {\n");
    for (method, _, target, kind, _, _, _, _, _, owned, node, _factory) in declarations {
        if kind == "call" && *owned {
            let receiver = if *node { _factory.clone() } else { "core".into() };
            output.push_str(&format!("{method:?} => Box::pin({receiver}.__operit_core_route_call_{method}(request)),\n"));
        }
    }
    output.push_str("_ => Box::pin(async move { Err(operit_link::CoreLinkError::methodNotFound(&request.methodName)) }) } }\n");
    output.push_str(
        "/// Dispatches one generated Space call on the runtime's main ChatServiceCore.\n",
    );
    output.push_str("pub async fn generated_space_call_on_chat_core(core: &mut operit_runtime::services::ChatServiceCore::ChatServiceCore, request: operit_link::CoreCallRequest) -> Result<operit_link::CoreValue, operit_link::CoreLinkError> {\n");
    output.push_str("    match request.methodName.as_str() {\n");
    for (method, _binding, _targetType, routeKind, _lifecycle, _permissionScope, _permissionCapability, _, _reverseItem, _owned, _node, _factory) in declarations {
        if routeKind == "call" && !*_owned {
            output.push_str(&format!(
                "        {method:?} => Box::pin(generated_space_call_on_chat_core_{method}(core, request)).await,\n"
            ));
        }
    }
    output.push_str("        _ => Err(operit_link::CoreLinkError::methodNotFound(&request.registryKey())),\n    }\n}\n\n");
    for (method, _binding, _targetType, routeKind, _lifecycle, _permissionScope, _permissionCapability, _, _reverseItem, _owned, _node, _factory) in declarations {
        if routeKind == "call" && !*_owned {
            let receiver = if *_node { _factory.as_str() } else { "core" };
            output.push_str(&format!(
                "/// Dispatches one generated Space call method on the runtime's main ChatServiceCore.\nasync fn generated_space_call_on_chat_core_{method}(core: &mut operit_runtime::services::ChatServiceCore::ChatServiceCore, request: operit_link::CoreCallRequest) -> Result<operit_link::CoreValue, operit_link::CoreLinkError> {{\n    {receiver}.__operit_core_route_call_{method}(request).await\n}}\n\n"
            ));
        }
    }
    output.push_str(
        "/// Reads one generated Space watch snapshot on the runtime's main ChatServiceCore.\n",
    );
    output.push_str("pub async fn generated_space_watch_snapshot_on_chat_core(core: &mut operit_runtime::services::ChatServiceCore::ChatServiceCore, request: &operit_link::CoreWatchRequest) -> Result<operit_link::CoreValue, operit_link::CoreLinkError> {\n");
    output.push_str("    match request.propertyName.as_str() {\n");
    for (method, _binding, _targetType, routeKind, _lifecycle, _permissionScope, _permissionCapability, _, _reverseItem, _owned, _node, _factory) in declarations {
        if matches!(routeKind.as_str(), "watch" | "event") {
            output.push_str(&format!("        {method:?} => Box::pin(generated_space_watch_snapshot_on_chat_core_{method}(core, request)).await,\n"));
        }
    }
    output.push_str("        _ => Err(operit_link::CoreLinkError::watchNotFound(&request.registryKey())),\n    }\n}\n\n");
    for (method, _binding, _targetType, routeKind, _lifecycle, _permissionScope, _permissionCapability, _, _reverseItem, _owned, _node, _factory) in declarations {
        if matches!(routeKind.as_str(), "watch" | "event") {
            let receiver = if *_node { _factory.as_str() } else { "core" };
            output.push_str(&format!(
                "/// Reads one generated Space watch snapshot method on the runtime's main ChatServiceCore.\nasync fn generated_space_watch_snapshot_on_chat_core_{method}(core: &mut operit_runtime::services::ChatServiceCore::ChatServiceCore, request: &operit_link::CoreWatchRequest) -> Result<operit_link::CoreValue, operit_link::CoreLinkError> {{\n    {receiver}.__operit_core_route_watch_snapshot_{method}(request).await\n}}\n\n"
            ));
        }
    }
    output.push_str("/// Opens one generated Space watch on the runtime's main ChatServiceCore.\n");
    output.push_str("pub async fn generated_space_watch_on_chat_core(core: &mut operit_runtime::services::ChatServiceCore::ChatServiceCore, request: operit_link::CoreWatchRequest, attachmentAdopter: std::sync::Arc<dyn Fn(Vec<operit_link::CoreStreamAttachment>) + Send + Sync>) -> Result<operit_link::CoreEventStream, operit_link::CoreLinkError> {\n");
    output.push_str("    match request.propertyName.as_str() {\n");
    for (method, _binding, _targetType, routeKind, _lifecycle, _permissionScope, _permissionCapability, _, _reverseItem, _owned, _node, _factory) in declarations {
        if matches!(routeKind.as_str(), "watch" | "event") {
            output.push_str(&format!(
                "        {method:?} => Box::pin(generated_space_watch_on_chat_core_{method}(core, request, attachmentAdopter)).await,\n"
            ));
        }
    }
    output.push_str("        _ => Err(operit_link::CoreLinkError::watchNotFound(&request.registryKey())),\n    }\n}\n\n");
    for (method, _binding, _targetType, routeKind, _lifecycle, _permissionScope, _permissionCapability, _, _reverseItem, _owned, _node, _factory) in declarations {
        if matches!(routeKind.as_str(), "watch" | "event") {
            let receiver = if *_node { _factory.as_str() } else { "core" };
            output.push_str(&format!(
                "/// Opens one generated Space watch method on the runtime's main ChatServiceCore.\nasync fn generated_space_watch_on_chat_core_{method}(core: &mut operit_runtime::services::ChatServiceCore::ChatServiceCore, request: operit_link::CoreWatchRequest, attachmentAdopter: std::sync::Arc<dyn Fn(Vec<operit_link::CoreStreamAttachment>) + Send + Sync>) -> Result<operit_link::CoreEventStream, operit_link::CoreLinkError> {{\n    {receiver}.__operit_core_route_watch_{method}(request, attachmentAdopter).await\n}}\n\n"
            ));
        }
    }
    output.push_str("/// Opens an annotated, authorized Space input on the existing main chat runtime.\n");
    output.push_str("pub fn generated_space_push_on_chat_core(holder: std::sync::Arc<tokio::sync::Mutex<operit_runtime::core::chat::ChatRuntimeHolder::ChatRuntimeHolder>>, request: operit_link::CorePushRequest) -> Result<Box<dyn operit_link::CoreLinkPushSession>, operit_link::CoreLinkError> {\n    match request.methodName.as_str() {\n");
    for (method, _, _, routeKind, _, _, _, _, item, owned, _node, _factory) in declarations {
        let receiver = if *_node { _factory.replace("core.toolPkgRouteHost()", "holder.getCore(operit_runtime::core::chat::ChatRuntimeSlot::ChatRuntimeSlot::MAIN).toolPkgRouteHost()") }
            else { "holder.getCore(operit_runtime::core::chat::ChatRuntimeSlot::ChatRuntimeSlot::MAIN)".to_string() };
        let consume = if *owned { format!("let pending = {{ let mut holder = holder.lock().await; {receiver}.__operit_core_route_push_{method}(request, input) }}; pending.await") } else { format!("let mut holder = holder.lock().await; {receiver}.__operit_core_route_push_{method}(request, input).await") };
        if routeKind != "push" { continue; }
        let item = item.replace("crate ::", "operit_runtime ::");
        output.push_str(&format!(r#"        {method:?} => {{
            let (sender, input) = operit_rslink_runtime::core_reverse_stream_channel::<{item}>();
            let (mut completion, result) = tokio::sync::oneshot::channel();
            operit_host_api::HostRuntimeTaskSchedulerHost::scheduleHostRuntimeAsyncTask(
                operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost().as_ref(),
                "operit-space-reverse-stream", Box::new(move || Box::pin(async move {{
                    let outcome = tokio::select! {{
                        biased;
                        _ = completion.closed() => return,
                        outcome = async {{
                            {consume}
                        }} => outcome,
                    }};
                    let _ = completion.send(outcome);
                }})),
            ).map_err(|error| operit_link::CoreLinkError::internal(error.to_string()))?;
            Ok(Box::new(operit_rslink_runtime::CoreReverseStreamSession::new(sender, result)))
        }}
"#));
    }
    output.push_str("        _ => Err(operit_link::CoreLinkError::methodNotFound(&request.methodName)),\n    }\n}\n");
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROUTE: &str = r#"
        impl Service {
            #[operit_core_route(binding = key, permission = "target:runtime.execute")]
            pub async fn execute(&mut self, key: String, value: u32) -> Result<String, String> {
                old_implementation();
            }
        }
    "#;

    /// Runs the production extractor and hash over a Rust source fixture.
    fn digest(source: &str) -> String {
        let mut declarations = BTreeSet::new();
        let mut signatures = BTreeSet::new();
        collect_routes(
            Path::new("runtime"),
            Path::new("runtime/Service.rs"),
            syn::parse_file(source).expect("parse route fixture"),
            &mut declarations,
            &mut signatures,
        );
        peer_protocol::fingerprint(&route_contract(&declarations, &signatures))
    }

    /// Proves implementation edits, documentation and formatting preserve identity.
    #[test]
    fn route_bodies_comments_and_formatting_do_not_change_protocol() {
        for changed in [
            ROUTE.replace("old_implementation();", "new_implementation().await;"),
            ROUTE.replace("pub async fn", "/// New documentation.\n pub async fn"),
            ROUTE.replace("value: u32", "value /* local comment */ : u32"),
            ROUTE.replace('\n', "\r\n"),
            ROUTE.replace("pub async", "async"),
        ] {
            assert_eq!(digest(ROUTE), digest(&changed));
        }
    }

    /// Ownership changes scheduling only; equivalent Future outputs keep the existing peer protocol.
    #[test]
    fn owned_future_capture_preserves_the_async_wire_contract() {
        let owned = ROUTE.replace("pub async fn", "pub fn").replace("-> Result<String, String>",
            "-> impl std::future::Future<Output = Result<String, String>> + 'static");
        assert_eq!(digest(ROUTE), digest(&owned));
        assert_ne!(digest(ROUTE), digest(&owned.replace("Output = Result<String, String>", "Output = Result<bool, String>")));
    }

    /// Proves unrelated DTOs, aliases, codecs and sync helpers cannot enter the hash.
    #[test]
    fn unannotated_types_and_methods_do_not_change_protocol() {
        let unrelated = r#"
            #[derive(Serialize, Deserialize)] struct Dto { changed: u64 }
            type Alias = u64;
            impl Serialize for Dto { fn serialize() { changed_codec(); } }
            impl Service {
                fn syncInternal(&self, data: Dto) { changed_sync_logic(); }
                fn helper(&self, changed: bool) { changed_helper(); }
            }
            #[cfg(test)] mod tests { #[test] fn local_test() {} }
        "#;
        assert_eq!(digest(ROUTE), digest(&format!("{ROUTE}\n{unrelated}")));
    }

    /// Proves externally visible signatures and route metadata still require a revision.
    #[test]
    fn route_signature_and_metadata_changes_change_protocol() {
        for changed in [
            ROUTE.replace("value: u32", "value: u64"),
            ROUTE.replace("value: u32", "renamed: u32"),
            ROUTE.replace("Result<String, String>", "Result<bool, String>"),
            ROUTE.replace("fn execute", "fn renamed"),
            ROUTE.replace("impl Service", "impl RenamedService"),
            ROUTE.replace("binding = key", "binding = value"),
            ROUTE.replace("target:runtime.execute", "caller:runtime.execute"),
            ROUTE.replace("target:runtime.execute", "target:runtime.read"),
            ROUTE.replace("binding = key", "binding = key, create_binding = \"runtime.execute\""),
            ROUTE.replace("pub async fn", "#[before_change_route] pub async fn"),
            ROUTE.replace("pub async fn", "#[after_change_route] pub async fn"),
        ] {
            assert_ne!(digest(ROUTE), digest(&changed), "{changed}");
        }
    }

    /// Proves route additions/removals matter while declaration and annotation order do not.
    #[test]
    fn route_set_is_order_independent() {
        let second = ROUTE.replace("fn execute", "fn another");
        let both = format!("{ROUTE}\n{second}");
        assert_ne!(digest(ROUTE), digest(&both));
        assert_eq!(digest(&both), digest(&format!("{second}\n{ROUTE}")));
        assert_eq!(digest(ROUTE), digest(&ROUTE.replace(
            "binding = key, permission = \"target:runtime.execute\"",
            "permission = \"target:runtime.execute\", binding = key",
        )));
    }

    /// Proves the local SDK exposure flag neither hides a route nor changes its contract.
    #[test]
    fn sdk_flag_preserves_route_coverage() {
        assert_eq!(digest(ROUTE), digest(&ROUTE.replace("binding = key", "binding = key, sdk")));
    }

    /// Proves watch and reverse-stream item types remain part of the route contract.
    #[test]
    fn stream_item_types_change_protocol() {
        let watch = ROUTE.replace("Result<String, String>", "StateFlow<String>");
        assert_ne!(digest(&watch), digest(&watch.replace("StateFlow<String>", "StateFlow<bool>")));
        let push = ROUTE.replace("value: u32", "value: ReverseStream<String>");
        assert_ne!(digest(&push), digest(&push.replace("ReverseStream<String>", "ReverseStream<bool>")));
    }

    /// Checks node-addressed call, watch and push generation against the same service factory.
    #[test]
    fn node_service_dispatch_supports_calls_event_streams_and_reverse_streams() {
        let source = r#"
            impl Service {
                pub fn getInstance(context: &HostManager) -> Self { todo!() }
                #[operit_core_route(target = node, permission = "target:runtime.execute")]
                pub fn list(&self, node: Option<String>) -> Result<Vec<String>, String> { todo!() }
                #[operit_core_route(target = node, permission = "target:runtime.execute", stream)]
                pub fn events(&self, node: Option<String>) -> EventStream { todo!() }
                #[operit_core_route(target = node, permission = "target:runtime.execute")]
                pub fn input(&self, values: ReverseStream<crate::Command>, node: Option<String>)
                    -> impl Future<Output = Result<(), String>> + 'static { async move { Ok(()) } }
            }
        "#;
        let mut declarations = BTreeSet::new();
        let mut signatures = BTreeSet::new();
        collect_routes(Path::new("runtime"), Path::new("runtime/Service.rs"),
            syn::parse_file(source).unwrap(), &mut declarations, &mut signatures);
        let dispatch = render_space_dispatch(&declarations);
        syn::parse_file(&dispatch).expect("generated dispatch must be valid Rust");
        assert!(declarations.iter().all(|route| route.10));
        assert_eq!(declarations.iter().find(|route| route.0 == "events").unwrap().3, "event");
        assert!(dispatch.contains("Service::getInstance(&core.toolPkgRouteHost().getContext()).__operit_core_route_call_list"));
        assert!(dispatch.contains("Service::getInstance(&core.toolPkgRouteHost().getContext()).__operit_core_route_watch_events"));
        assert!(dispatch.contains("core_reverse_stream_channel::<operit_runtime :: Command>"));
        assert!(dispatch.contains(".__operit_core_route_push_input(request, input) }"));
        assert_eq!(digest(source), digest(&source.replace("getInstance(context: &HostManager)", "getInstance()")),
            "factory mechanics must not affect the route wire contract");
    }
}
