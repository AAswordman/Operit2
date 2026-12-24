use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::parse::{Parse, ParseStream};
use syn::{
    parse_macro_input, Error, FnArg, GenericArgument, Ident, ImplItemFn, LitStr, Pat,
    PathArguments, ReturnType, Token, Type,
};

struct CoreRouteArguments {
    binding: Ident,
    permission: LitStr,
    sdk: bool,
    stream: bool,
}

impl Parse for CoreRouteArguments {
    /// Parses the address argument and permission owned by one routed method annotation.
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let mut binding = None;
        let mut target = None;
        let mut permission = None;
        let mut sdk = false;
        let mut stream = false;
        let mut create_binding = None;
        while !input.is_empty() {
            let name: Ident = input.parse()?;
            if name == "binding" {
                input.parse::<Token![=]>()?;
                binding = Some(input.parse::<Ident>()?);
            } else if name == "target" {
                input.parse::<Token![=]>()?;
                target = Some(input.parse::<Ident>()?);
            } else if name == "permission" {
                input.parse::<Token![=]>()?;
                permission = Some(input.parse::<LitStr>()?);
            } else if name == "create_binding" {
                input.parse::<Token![=]>()?;
                create_binding = Some(input.parse::<LitStr>()?);
            } else if name == "sdk" {
                sdk = true;
            } else if name == "stream" {
                stream = true;
            } else {
                return Err(Error::new(
                    name.span(),
                    "expected `binding = argument`, `target = argument`, `permission = \"scope:capability\"`, `create_binding = \"capability\"`, `stream`, or `sdk`",
                ));
            }
            if input.peek(Token![,]) {
                input.parse::<Token![,]>()?;
            }
        }
        if binding.is_some() && target.is_some() {
            return Err(input.error("choose either `binding` or `target`"));
        }
        if target.is_some() && create_binding.is_some() {
            return Err(input.error("node routes cannot create bindings"));
        }
        let binding = binding.or(target).ok_or_else(|| input.error("missing `binding = argument` or `target = argument`"))?;
        if let Some(permission) = &permission {
            validate_permission(permission)?;
        }
        if let Some(capability) = create_binding {
            if capability.value().trim().is_empty() {
                return Err(Error::new(capability.span(), "binding creation requires a target capability"));
            }
        }
        let permission = permission.unwrap_or_else(|| LitStr::new("", binding.span()));
        Ok(Self {
            binding,
            permission,
            sdk,
            stream,
        })
    }
}

/// Validates one explicit route permission scope and capability identifier.
fn validate_permission(permission: &LitStr) -> syn::Result<()> {
    let value = permission.value();
    let Some((scope, capability)) = value.split_once(':') else {
        return Err(Error::new(
            permission.span(),
            "route permission must use `caller:capability` or `target:capability`",
        ));
    };
    if scope != "caller" && scope != "target"
        || capability.trim().is_empty()
        || capability.contains(':')
    {
        return Err(Error::new(
            permission.span(),
            "route permission must use `caller:capability` or `target:capability`",
        ));
    }
    Ok(())
}

/// Wraps one routed method and preserves its local implementation under a generated name.
#[proc_macro_attribute]
pub fn operit_core_route(attribute: TokenStream, item: TokenStream) -> TokenStream {
    let arguments = parse_macro_input!(attribute as CoreRouteArguments);
    let function = parse_macro_input!(item as ImplItemFn);
    match expand_core_route(arguments, function) {
        Ok(tokens) => tokens.into(),
        Err(error) => error.into_compile_error().into(),
    }
}

/// Marks one reverse-stream method as an explicit external Plugin SDK route.
#[proc_macro_attribute]
pub fn operit_plugin_sdk_expose(_attribute: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Reads the same explicit ownership contract used by generated local proxy dispatch.
fn owned_future_output(output: &ReturnType) -> Option<&Type> {
    let ReturnType::Type(_, ty) = output else { return None; };
    let Type::ImplTrait(future) = ty.as_ref() else { return None; };
    if !future.bounds.iter().any(|bound| matches!(bound,
        syn::TypeParamBound::Lifetime(lifetime) if lifetime.ident == "static")) { return None; }
    for bound in &future.bounds {
        let syn::TypeParamBound::Trait(bound) = bound else { continue; };
        let segment = bound.path.segments.last()?;
        if segment.ident != "Future" { continue; }
        let PathArguments::AngleBracketed(args) = &segment.arguments else { continue; };
        for argument in &args.args {
            if let GenericArgument::AssocType(output) = argument {
                if output.ident == "Output" { return Some(&output.ty); }
            }
        }
    }
    None
}

/// Captures routed operations synchronously and exposes only futures independent of the service borrow.
fn expand_owned_core_route(arguments: CoreRouteArguments, mut function: ImplItemFn, output: Type)
    -> syn::Result<proc_macro2::TokenStream> {
    let original = function.sig.ident.clone();
    let local = format_ident!("__operit_core_local_{}", original);
    let call = format_ident!("__operit_core_route_call_{}", original);
    let push = format_ident!("__operit_core_route_push_{}", original);
    let watch_snapshot = format_ident!("__operit_core_route_watch_snapshot_{}", original);
    let watch = format_ident!("__operit_core_route_watch_{}", original);
    let binding = format_ident!("__operit_core_binding_{}", original);
    let permission = format_ident!("__operit_core_permission_{}", original);
    let binding_name = arguments.binding.to_string();
    let permission_value = arguments.permission;
    let names = function_argument_names(&function)?;
    if !names.iter().any(|name| name == &arguments.binding) {
        return Err(Error::new_spanned(&function.sig, "Binding argument is missing"));
    }
    let reverse = function.sig.inputs.iter().filter_map(|arg| {
        let FnArg::Typed(arg) = arg else { return None; };
        let Type::Path(ty) = arg.ty.as_ref() else { return None; };
        if ty.path.segments.last()?.ident != "ReverseStream" { return None; }
        let Pat::Ident(name) = arg.pat.as_ref() else { return None; };
        Some((name.ident.clone(), arg.ty.clone()))
    }).collect::<Vec<_>>();
    if reverse.len() > 1 { return Err(Error::new_spanned(&function.sig, "Routed methods accept one ReverseStream input")); }
    let entries = names.iter().filter(|name| reverse.first().map(|v| &v.0) != Some(*name)).map(|name| quote! {
        operit_rslink_runtime::core_arg_entry(stringify!(#name), &#name)
            .expect("annotated route argument must be serializable")
    });
    let route_args = quote! { operit_rslink_runtime::core_route_args(vec![#(#entries),*]) };
    let logical_output: ReturnType = syn::parse_quote!(-> #output);
    let is_state_flow = return_type_is_state_flow(&logical_output);
    let decode_response = route_call_decode(&logical_output);
    let remote = if let Some((input, _)) = reverse.first() {
        quote! { operit_rslink_runtime::core_route_reverse_stream(
            runtime.as_ref(), stringify!(#original), args, #input).await.map_err(|error| error.message) }
    } else { quote! {
        let __core_route_response = operit_rslink_runtime::core_route_call_response(
            runtime.as_ref(), stringify!(#original), args).await;
        #decode_response
    } };
    let route_dispatch = if is_state_flow {
        quote! {
            if let Some(runtime) = operit_link::coreRouteRuntime() {
                let args = #route_args;
                if runtime.shouldRouteWatch(stringify!(#original), &args)
                    .expect("annotated route resolution failed") {
                    return Box::pin(async move {
                        match operit_rslink_runtime::core_route_state_flow(
                            runtime.clone(), stringify!(#original), args,
                        ).await {
                            Ok(flow) => flow,
                            Err(error) => panic!("annotated route watch failed: {:?}", error),
                        }
                    }) as std::pin::Pin<Box<dyn std::future::Future<Output = #output> + 'static>>;
                }
                if runtime.shouldUseLocalWatchSource(stringify!(#original), &args)
                    .expect("annotated route local source resolution failed") {
                    let pending = self.#local(#(#names),*);
                    return Box::pin(async move {
                        match operit_rslink_runtime::core_route_state_flow_with_local_source(
                            runtime.clone(), stringify!(#original), args, pending.await,
                        ).await {
                            Ok(flow) => flow,
                            Err(error) => panic!("annotated route watch with local source failed: {:?}", error),
                        }
                    }) as std::pin::Pin<Box<dyn std::future::Future<Output = #output> + 'static>>;
                }
            }
        }
    } else {
        quote! {
            if let Some(runtime) = operit_link::coreRouteRuntime() {
                let args = #route_args;
                if runtime.shouldRoute(stringify!(#original), &args).expect("annotated route resolution failed") {
                    return Box::pin(async move { #remote })
                        as std::pin::Pin<Box<dyn std::future::Future<Output = #output> + 'static>>;
                }
            }
        }
    };
    let signature = function.sig.clone();
    let attrs = function.attrs.clone();
    let vis = function.vis.clone();
    let decode = function.sig.inputs.iter().filter_map(|arg| {
        let FnArg::Typed(arg) = arg else { return None; };
        let Pat::Ident(name) = arg.pat.as_ref() else { return None; };
        if reverse.first().map(|v| &v.0) == Some(&name.ident) { return None; }
        let name = &name.ident;
        let ty = owned_decode_type(&arg.ty);
        Some(quote! { let #name: #ty = operit_rslink_runtime::decode_core_arg(&mut args, stringify!(#name))?; })
    }).collect::<Vec<_>>();
    let encoding = render_return_encoding(&logical_output);
    let helper = if let Some((input, ty)) = reverse.first() { quote! {
        /// Captures a typed input consumer before releasing the chat runtime lock.
        #[doc(hidden)]
        #vis fn #push(&mut self, request: operit_link::CorePushRequest, #input: #ty)
            -> impl std::future::Future<Output = Result<(), operit_link::CoreLinkError>> + 'static {
            let pending = (|| -> Result<_, operit_link::CoreLinkError> {
                let mut args = operit_rslink_runtime::object_args(request.args)?;
                #(#decode)*
                Ok(self.#local(#(#names),*))
            })();
            async move { pending?.await.map_err(|error| operit_link::CoreLinkError::internal(error.to_string())) }
        }
    } } else if is_state_flow { quote! {
        /// Captures the local watch source before releasing the service borrow.
        #[doc(hidden)]
        #vis fn #watch_snapshot(&mut self, request: &operit_link::CoreWatchRequest)
            -> impl std::future::Future<Output = Result<operit_link::CoreValue, operit_link::CoreLinkError>> + 'static {
            let pending = (|| -> Result<_, operit_link::CoreLinkError> {
                let mut args = operit_rslink_runtime::object_args(request.args.clone())?;
                #(#decode)*
                Ok(self.#local(#(#names),*))
            })();
            async move {
                let state_flow = pending?.await;
                operit_rslink_runtime::to_core_value(state_flow.value())
            }
        }

        /// Captures the local watch source and opens its stream without borrowing the service.
        #[doc(hidden)]
        #vis fn #watch(
            &mut self, request: operit_link::CoreWatchRequest,
            attachmentAdopter: std::sync::Arc<
                dyn Fn(Vec<operit_link::CoreStreamAttachment>) + Send + Sync,
            >,
        ) -> impl std::future::Future<Output = Result<operit_link::CoreEventStream, operit_link::CoreLinkError>> + 'static {
            let pending = (|| -> Result<_, operit_link::CoreLinkError> {
                let mut args = operit_rslink_runtime::object_args(request.args.clone())?;
                #(#decode)*
                Ok(self.#local(#(#names),*))
            })();
            async move {
                let state_flow = pending?.await;
                operit_rslink_runtime::core_state_flow_event_stream(state_flow, request, attachmentAdopter)
            }
        }
    } } else { quote! {
        /// Captures a value operation before releasing the chat runtime lock.
        #[doc(hidden)]
        #vis fn #call(&mut self, request: operit_link::CoreCallRequest)
            -> impl std::future::Future<Output = Result<operit_link::CoreValue, operit_link::CoreLinkError>> + 'static {
            let pending = (|| -> Result<_, operit_link::CoreLinkError> {
                let mut args = operit_rslink_runtime::object_args(request.args)?;
                #(#decode)*
                Ok(self.#local(#(#names),*))
            })();
            async move { let __core_result = pending?.await; #encoding }
        }
    } };
    function.sig.ident = local.clone();
    Ok(quote! {
        #(#attrs)*
        #vis #signature {
            #route_dispatch
            Box::pin(self.#local(#(#names),*))
                as std::pin::Pin<Box<dyn std::future::Future<Output = #output> + 'static>>
        }
        #[doc(hidden)]
        #function
        #[doc(hidden)]
        #vis fn #binding() -> &'static str { #binding_name }
        #[doc(hidden)]
        #vis fn #permission() -> &'static str { #permission_value }
        #helper
    })
}

/// Generates the public routed entry point and its protocol-safe local implementation.
fn expand_core_route(
    arguments: CoreRouteArguments,
    mut function: ImplItemFn,
) -> syn::Result<proc_macro2::TokenStream> {
    let event_stream = arguments.stream;
    if let Some(output) = owned_future_output(&function.sig.output).cloned() {
        return expand_owned_core_route(arguments, function, output);
    }
    let original_name = function.sig.ident.clone();
    let local_name = format_ident!("__operit_core_local_{}", original_name);
    let binding_argument = arguments.binding;
    let permission = arguments.permission;
    let permission_value = permission.value();
    let argument_names = function_argument_names(&function)?;
    let reverse_arguments = function.sig.inputs.iter().filter_map(|argument| {
        let FnArg::Typed(argument) = argument else { return None };
        let Type::Path(path) = argument.ty.as_ref() else { return None };
        if path.path.segments.last()?.ident != "ReverseStream" { return None }
        let Pat::Ident(pattern) = argument.pat.as_ref() else { return None };
        Some(pattern.ident.clone())
    }).collect::<Vec<_>>();
    if reverse_arguments.len() > 1 {
        return Err(Error::new_spanned(&function.sig, "routed methods accept one ReverseStream input"));
    }
    let reverse_argument = reverse_arguments.first();
    if reverse_argument.is_some() && function.sig.asyncness.is_none() {
        return Err(Error::new_spanned(&function.sig, "ReverseStream routes require an async method"));
    }
    if !argument_names.iter().any(|name| name == &binding_argument) {
        return Err(Error::new(
            binding_argument.span(),
            format!(
                "routed method `{original_name}` does not declare binding argument `{binding_argument}`"
            ),
        ));
    }

    let local_signature = {
        let mut signature = function.sig.clone();
        signature.ident = local_name.clone();
        signature
    };
    let local_body = function.block.clone();
    let preserved_attrs = function
        .attrs
        .iter()
        .filter(|attribute| !attribute.path().is_ident("operit_core_route"))
        .cloned()
        .collect::<Vec<_>>();
    let visibility = function.vis.clone();
    let receiver = function.sig.receiver().is_some();
    let call_arguments = argument_names.iter().map(|name| quote!(#name));
    let local_call = if receiver {
        quote!(self.#local_name(#(#call_arguments),*))
    } else {
        quote!(Self::#local_name(#(#call_arguments),*))
    };
    let call_expression = if function.sig.asyncness.is_some() {
        quote!(#local_call.await)
    } else {
        local_call
    };
    let wrapper_signature = function.sig.clone();
    let wrapper_attrs = preserved_attrs.clone();
    let binding_name = binding_argument.to_string();
    let route_metadata_name = format_ident!("__operit_core_binding_{}", original_name);
    let route_permission_name = format_ident!("__operit_core_permission_{}", original_name);
    let call_helper_name = format_ident!("__operit_core_route_call_{}", original_name);
    let watch_snapshot_helper_name =
        format_ident!("__operit_core_route_watch_snapshot_{}", original_name);
    let watch_helper_name = format_ident!("__operit_core_route_watch_{}", original_name);
    let route_arg_entries = argument_names
        .iter()
        .filter(|name| reverse_argument != Some(*name))
        .map(|name| {
            quote! {
                operit_rslink_runtime::core_arg_entry(stringify!(#name), &#name)
                    .expect("annotated route argument must be serializable")
            }
        })
        .collect::<Vec<_>>();
    let route_args_value = quote! {
        operit_rslink_runtime::core_route_args(vec![#(#route_arg_entries),*])
    };
    let route_call_decode = route_call_decode(&function.sig.output);
    let route_wrapper_body = if let Some(input) = reverse_argument {
        quote! {
            if let Some(__core_route_runtime) = operit_link::coreRouteRuntime() {
                let __core_route_args_value = #route_args_value;
                if __core_route_runtime.shouldRoute(stringify!(#original_name), &__core_route_args_value)
                    .expect("annotated route resolution failed") {
                    return operit_rslink_runtime::core_route_reverse_stream(
                        __core_route_runtime.as_ref(), stringify!(#original_name),
                        __core_route_args_value, #input,
                    ).await.map_err(|error| error.message);
                }
            }
            #call_expression
        }
    } else if return_type_is_state_flow(&function.sig.output) {
        let remote_flow = quote! {
            match operit_rslink_runtime::core_route_state_flow(
                __core_route_runtime.clone(),
                stringify!(#original_name),
                __core_route_args_value,
            )
                .await
            {
                Ok(__core_route_flow) => return __core_route_flow,
                Err(__core_route_error) => panic!(
                    "annotated route watch failed: {:?}",
                    __core_route_error
                ),
            }
        };
        let local_source_flow = quote! {
            match operit_rslink_runtime::core_route_state_flow_with_local_source(
                __core_route_runtime.clone(),
                stringify!(#original_name),
                __core_route_args_value,
                #call_expression,
            )
                .await
            {
                Ok(__core_route_flow) => return __core_route_flow,
                Err(__core_route_error) => panic!(
                    "annotated route watch with local source failed: {:?}",
                    __core_route_error
                ),
            }
        };
        if function.sig.asyncness.is_some() {
            quote! {
                if let Some(__core_route_runtime) = operit_link::coreRouteRuntime() {
                    let __core_route_args_value = #route_args_value;
                    if __core_route_runtime
                        .shouldRouteWatch(stringify!(#original_name), &__core_route_args_value)
                        .expect("annotated route resolution failed") {
                        #remote_flow
                    }
                    if __core_route_runtime
                        .shouldUseLocalWatchSource(stringify!(#original_name), &__core_route_args_value)
                        .expect("annotated route local source resolution failed") {
                        #local_source_flow
                    }
                }
                #call_expression
            }
        } else {
            quote! {
                #call_expression
            }
        }
    } else if function.sig.asyncness.is_some() {
        quote! {
            if let Some(__core_route_runtime) = operit_link::coreRouteRuntime() {
                let __core_route_args_value = #route_args_value;
                if __core_route_runtime
                    .shouldRoute(stringify!(#original_name), &__core_route_args_value)
                    .expect("annotated route resolution failed") {
                    let __core_route_response = operit_rslink_runtime::core_route_call_response(
                            __core_route_runtime.as_ref(),
                            stringify!(#original_name),
                            __core_route_args_value,
                        )
                        .await;
                    return #route_call_decode;
                }
            }
            #call_expression
        }
    } else {
        quote! {
            #call_expression
        }
    };

    let route_helpers = if let Some(input) = reverse_argument {
        let push_helper_name = format_ident!("__operit_core_route_push_{}", original_name);
        let input_type = function.sig.inputs.iter().find_map(|arg| match arg {
            FnArg::Typed(arg) if matches!(arg.pat.as_ref(), Pat::Ident(p) if p.ident == *input) => Some(arg.ty.clone()),
            _ => None,
        }).expect("reverse input type");
        let decode = function.sig.inputs.iter().filter_map(|arg| match arg {
            FnArg::Typed(arg) => match arg.pat.as_ref() {
                Pat::Ident(p) if p.ident != *input => {
                    let name = &p.ident; let ty = owned_decode_type(&arg.ty);
                    Some(quote! { let #name: #ty = operit_rslink_runtime::decode_core_arg(&mut __core_args, stringify!(#name))?; })
                }
                _ => None,
            },
            _ => None,
        });
        quote! {
            /// Consumes one authorized typed input using the service's local implementation.
            #[doc(hidden)]
            #visibility async fn #push_helper_name(
                &mut self, request: operit_link::CorePushRequest, #input: #input_type,
            ) -> Result<(), operit_link::CoreLinkError> {
                let mut __core_args = operit_rslink_runtime::object_args(request.args)?;
                #(#decode)*
                #call_expression.map_err(|error| operit_link::CoreLinkError::internal(error.to_string()))
            }

            /// Rejects value calls to a service whose input is a ReverseStream.
            #[doc(hidden)]
            #visibility async fn #call_helper_name(
                &mut self, _request: &operit_link::CoreCallRequest,
            ) -> Result<operit_link::CoreValue, operit_link::CoreLinkError> {
                Err(operit_link::CoreLinkError::new("REVERSE_STREAM_REQUIRES_PUSH", "ReverseStream requires the Push transport"))
            }
        }
    } else { render_route_helpers(
        &function,
        &local_name,
        &call_helper_name,
        &watch_snapshot_helper_name,
        &watch_helper_name,
        event_stream,
    ) };

    function.sig = local_signature.clone();
    function.block = local_body;
    function.attrs = preserved_attrs;
    function.vis = visibility.clone();

    Ok(quote! {
        #(#wrapper_attrs)*
        #visibility
        #wrapper_signature {
            #route_wrapper_body
        }

        #[doc(hidden)]
        #function

        #[doc(hidden)]
        #visibility fn #route_metadata_name() -> &'static str {
            #binding_name
        }

        #[doc(hidden)]
        #visibility fn #route_permission_name() -> &'static str {
            #permission_value
        }

        #route_helpers
    })
}

/// Generates protocol-facing helpers inside the annotated implementation.
fn render_route_helpers(
    function: &ImplItemFn,
    local_name: &Ident,
    call_helper_name: &Ident,
    watch_snapshot_helper_name: &Ident,
    watch_helper_name: &Ident,
    event_stream: bool,
) -> proc_macro2::TokenStream {
    let argument_specs = function
        .sig
        .inputs
        .iter()
        .filter_map(|argument| match argument {
            FnArg::Receiver(_) => None,
            FnArg::Typed(argument) => match argument.pat.as_ref() {
                Pat::Ident(pattern) => Some((pattern.ident.clone(), argument.ty.clone())),
                _ => None,
            },
        })
        .collect::<Vec<_>>();
    let decode_statements = argument_specs
        .iter()
        .map(|(name, ty)| {
            let wire_type = owned_decode_type(ty);
            let call_expression = if matches!(ty.as_ref(), Type::Reference(_)) {
                quote! { &#name }
            } else {
                quote! { #name }
            };
            quote! {
                let #name: #wire_type = operit_rslink_runtime::decode_core_arg(
                    &mut __core_args,
                    stringify!(#name),
                )?;
                let _ = &#call_expression;
            }
        })
        .collect::<Vec<_>>();
    let call_arguments = argument_specs
        .iter()
        .map(|(name, ty)| {
            if matches!(ty.as_ref(), Type::Reference(_)) {
                quote! { &#name }
            } else {
                quote! { #name }
            }
        })
        .collect::<Vec<_>>();
    let call_expression = if function.sig.asyncness.is_some() {
        quote! { self.#local_name(#(#call_arguments),*).await }
    } else {
        quote! { self.#local_name(#(#call_arguments),*) }
    };
    let asynchronous = function.sig.asyncness.is_some();
    if event_stream {
        let snapshot = render_route_helper(
            asynchronous,
            watch_snapshot_helper_name,
            quote! { _request: &operit_link::CoreWatchRequest },
            quote! { operit_link::CoreValue },
            quote! {
                Err(operit_link::CoreLinkError::new("EVENT_STREAM_HAS_NO_SNAPSHOT", "Event streams require a watch"))
            },
        );
        let watch = render_route_helper(
            asynchronous,
            watch_helper_name,
            quote! {
                request: operit_link::CoreWatchRequest,
                _attachmentAdopter: std::sync::Arc<dyn Fn(Vec<operit_link::CoreStreamAttachment>) + Send + Sync>
            },
            quote! { operit_link::CoreEventStream },
            quote! {
                let mut __core_args = operit_rslink_runtime::object_args(request.args.clone())?;
                #(#decode_statements)*
                Ok(operit_rslink_runtime::core_json_event_stream(#call_expression, request))
            },
        );
        return quote! {
            /// Rejects snapshots for an ordered event source without a current value.
            #snapshot

            /// Opens the annotated local event source through the shared Link stream adapter.
            #watch
        };
    }
    let return_encoding = render_return_encoding(&function.sig.output);
    let is_state_flow = return_type_is_state_flow(&function.sig.output);
    if !is_state_flow {
        let call = render_route_helper(
            asynchronous,
            call_helper_name,
            quote! { request: operit_link::CoreCallRequest },
            quote! { operit_link::CoreValue },
            quote! {
                let mut __core_args = operit_rslink_runtime::object_args(request.args)?;
                #(#decode_statements)*
                let __core_result = #call_expression;
                #return_encoding
            },
        );
        return quote! {
            /// Encodes one local value operation for the Link call protocol.
            #call
        };
    }
    let snapshot = render_route_helper(
        asynchronous,
        watch_snapshot_helper_name,
        quote! { request: &operit_link::CoreWatchRequest },
        quote! { operit_link::CoreValue },
        quote! {
            let mut __core_args = operit_rslink_runtime::object_args(request.args.clone())?;
            #(#decode_statements)*
            operit_rslink_runtime::to_core_value((#call_expression).value())
        },
    );
    let watch = render_route_helper(
        asynchronous,
        watch_helper_name,
        quote! {
            request: operit_link::CoreWatchRequest,
            attachmentAdopter: std::sync::Arc<
                dyn Fn(Vec<operit_link::CoreStreamAttachment>) + Send + Sync,
            >
        },
        quote! { operit_link::CoreEventStream },
        quote! {
            let mut __core_args = operit_rslink_runtime::object_args(request.args.clone())?;
            #(#decode_statements)*
            let state_flow = #call_expression;
            operit_rslink_runtime::core_state_flow_event_stream(
                state_flow,
                request,
                attachmentAdopter,
            )
        },
    );
    quote! {
        /// Reads the current local StateFlow value for a Link snapshot.
        #snapshot

        /// Opens the local StateFlow through the shared Link stream adapter.
        #watch
    }
}

/// Keeps async sources lazy and completes synchronous operations before returning an owned ready future.
fn render_route_helper(
    asynchronous: bool,
    name: &Ident,
    parameters: proc_macro2::TokenStream,
    output: proc_macro2::TokenStream,
    body: proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    let result = quote! { Result<#output, operit_link::CoreLinkError> };
    if asynchronous {
        quote! {
            #[doc(hidden)]
            pub async fn #name(&mut self, #parameters) -> #result {
                #body
            }
        }
    } else {
        quote! {
            #[doc(hidden)]
            pub fn #name(&mut self, #parameters) -> std::future::Ready<#result> {
                std::future::ready((|| -> #result { #body })())
            }
        }
    }
}

/// Returns an owned type suitable for decoding one wire argument.
fn owned_decode_type(ty: &Type) -> proc_macro2::TokenStream {
    match ty {
        Type::Reference(reference) => quote! { #reference.elem },
        _ => quote! { #ty },
    }
}

/// Renders Result-aware Link encoding for one annotated method return type.
fn render_return_encoding(output: &ReturnType) -> proc_macro2::TokenStream {
    let ReturnType::Type(_, ty) = output else {
        return quote! { Ok(operit_link::CoreValue::Null) };
    };
    if is_unit_type(ty) {
        return quote! { Ok(operit_link::CoreValue::Null) };
    }
    if let Some((ok_type, _error_type)) = result_arguments(ty) {
        if is_unit_type(ok_type) {
            return quote! {
                match __core_result {
                    Ok(()) => Ok(operit_link::CoreValue::Null),
                    Err(error) => Err(operit_link::CoreLinkError::internal(error.to_string())),
                }
            };
        }
        return quote! {
            match __core_result {
                Ok(value) => operit_rslink_runtime::to_core_value(value),
                Err(error) => Err(operit_link::CoreLinkError::internal(error.to_string())),
            }
        };
    }
    quote! {
        operit_rslink_runtime::to_core_value(__core_result)
    }
}

/// Returns the two generic arguments of a Result type.
fn result_arguments(ty: &Type) -> Option<(&Type, &Type)> {
    let Type::Path(path) = ty else {
        return None;
    };
    let segment = path.path.segments.last()?;
    if segment.ident != "Result" {
        return None;
    }
    let PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return None;
    };
    let mut types = arguments.args.iter().filter_map(|argument| match argument {
        GenericArgument::Type(ty) => Some(ty),
        _ => None,
    });
    Some((types.next()?, types.next()?))
}

/// Returns whether a type is the unit type.
fn is_unit_type(ty: &Type) -> bool {
    matches!(ty, Type::Tuple(tuple) if tuple.elems.is_empty())
}

/// Returns whether a type is the standard String type.
fn is_string_type(ty: &Type) -> bool {
    let Type::Path(path) = ty else {
        return false;
    };
    path.path
        .segments
        .last()
        .is_some_and(|segment| segment.ident == "String")
}

/// Returns whether a method returns a StateFlow.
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

/// Decodes one routed call response into the annotated method's declared return type.
fn route_call_decode(output: &ReturnType) -> proc_macro2::TokenStream {
    let ReturnType::Type(_, ty) = output else {
        return quote! { () };
    };
    if is_unit_type(ty) {
        return quote! {
            operit_rslink_runtime::decode_core_call_unit_response(__core_route_response)
                .expect("annotated route call failed");
            ()
        };
    }
    if let Some((ok_type, error_type)) = result_arguments(ty) {
        if is_unit_type(ok_type) {
            if is_string_type(error_type) {
                return quote! {
                    operit_rslink_runtime::decode_core_call_unit_response(__core_route_response)
                        .map_err(|error| error.to_string())
                };
            }
            return quote! {
                {
                    operit_rslink_runtime::decode_core_call_unit_response(__core_route_response)
                        .expect("annotated route call failed");
                    Ok(())
                }
            };
        }
        if is_string_type(error_type) {
            return quote! {
                operit_rslink_runtime::decode_core_call_response::<#ok_type>(__core_route_response)
                    .map_err(|error| error.to_string())
            };
        }
        return quote! {
            Ok(
                operit_rslink_runtime::decode_core_call_response::<#ok_type>(__core_route_response)
                    .expect("annotated route response failed to decode")
            )
        };
    }
    quote! {
        operit_rslink_runtime::decode_core_call_response(__core_route_response)
        .expect("annotated route response failed to decode")
    }
}

/// Extracts simple identifier arguments used by the generated local wrapper call.
fn function_argument_names(function: &ImplItemFn) -> syn::Result<Vec<Ident>> {
    function
        .sig
        .inputs
        .iter()
        .filter_map(|argument| match argument {
            FnArg::Receiver(_) => None,
            FnArg::Typed(argument) => Some(match argument.pat.as_ref() {
                Pat::Ident(pattern) => Ok(pattern.ident.clone()),
                pattern => Err(Error::new_spanned(
                    pattern,
                    "routed methods require identifier argument patterns",
                )),
            }),
        })
        .collect()
}

/// Preserves an internal method marker while excluding it from generated public Core APIs.
#[proc_macro_attribute]
pub fn operit_core_internal(_attribute: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Marks the lifecycle callback invoked immediately before a Core route change.
#[proc_macro_attribute]
pub fn before_change_route(_attribute: TokenStream, item: TokenStream) -> TokenStream {
    item
}

/// Marks the lifecycle callback invoked after a Core route reaches its target.
#[proc_macro_attribute]
pub fn after_change_route(_attribute: TokenStream, item: TokenStream) -> TokenStream {
    item
}

#[cfg(test)]
mod tests {
    use super::*;
    use quote::ToTokens;

    /// Expands a sample route into methods without requiring the node runtime dependencies.
    fn expanded_methods(function: ImplItemFn, stream: bool) -> Vec<ImplItemFn> {
        let arguments = CoreRouteArguments {
            binding: syn::parse_quote!(chat_id),
            permission: syn::parse_quote!(""),
            sdk: false,
            stream,
        };
        let expanded = expand_core_route(arguments, function).expect("route expansion");
        let implementation: syn::ItemImpl = syn::parse2(quote! { impl Service { #expanded } })
            .expect("generated methods must parse");
        implementation.items.into_iter().filter_map(|item| match item {
            syn::ImplItem::Fn(method) => Some(method),
            _ => None,
        }).collect()
    }

    /// Selects the protocol helpers generated for one sample route.
    fn protocol_helpers(methods: &[ImplItemFn]) -> Vec<&ImplItemFn> {
        methods.iter().filter(|method| {
            method.sig.ident.to_string().starts_with("__operit_core_route_")
        }).collect()
    }

    /// Checks that synchronous call, StateFlow, and event helpers complete before returning Ready.
    #[test]
    fn synchronous_helpers_return_owned_ready_results() {
        let cases: [(ImplItemFn, bool, usize); 3] = [
            (syn::parse_quote! {
                pub fn sample(&mut self, chat_id: String) -> Result<(), String> { Ok(()) }
            }, false, 1),
            (syn::parse_quote! {
                pub fn sample(&mut self, chat_id: String) -> StateFlow<String> { unimplemented!() }
            }, false, 2),
            (syn::parse_quote! {
                pub fn sample(&mut self, chat_id: String) -> Events { unimplemented!() }
            }, true, 2),
        ];
        for (source, stream, count) in cases {
            let methods = expanded_methods(source, stream);
            let helpers = protocol_helpers(&methods);
            assert_eq!(helpers.len(), count);
            for helper in helpers {
                assert!(helper.sig.asyncness.is_none());
                let ReturnType::Type(_, output) = &helper.sig.output else { panic!("missing output") };
                let Type::Path(output) = output.as_ref() else { panic!("expected concrete Ready") };
                assert_eq!(output.path.segments.last().unwrap().ident, "Ready");
                let [syn::Stmt::Expr(syn::Expr::Call(ready), None)] = helper.block.stmts.as_slice()
                    else { panic!("expected immediate ready result") };
                assert_eq!(ready.func.to_token_stream().to_string(), "std :: future :: ready");
                let syn::Expr::Call(operation) = &ready.args[0] else { panic!("operation must run immediately") };
                let syn::Expr::Paren(operation) = operation.func.as_ref() else { panic!("expected closure") };
                let syn::Expr::Closure(operation) = operation.expr.as_ref() else { panic!("expected closure") };
                assert!(operation.asyncness.is_none());
            }
        }
    }

    /// Checks that genuinely async sources retain their existing async protocol helpers.
    #[test]
    fn asynchronous_helpers_remain_async() {
        let cases: [(ImplItemFn, bool, usize); 3] = [
            (syn::parse_quote! {
                pub async fn sample(&mut self, chat_id: String) -> String { chat_id }
            }, false, 1),
            (syn::parse_quote! {
                pub async fn sample(&mut self, chat_id: String) -> StateFlow<String> { unimplemented!() }
            }, false, 2),
            (syn::parse_quote! {
                pub async fn sample(&mut self, chat_id: String) -> Events { unimplemented!() }
            }, true, 2),
        ];
        for (source, stream, count) in cases {
            let methods = expanded_methods(source, stream);
            let helpers = protocol_helpers(&methods);
            assert_eq!(helpers.len(), count);
            assert!(helpers.iter().all(|helper| helper.sig.asyncness.is_some()));
        }
    }

    /// Collects exact generated identifiers for checking watch versus call protocol selection.
    fn identifiers(tokens: proc_macro2::TokenStream) -> std::collections::BTreeSet<String> {
        let mut names = std::collections::BTreeSet::new();
        for token in tokens {
            match token {
                proc_macro2::TokenTree::Ident(name) => { names.insert(name.to_string()); }
                proc_macro2::TokenTree::Group(group) => names.extend(identifiers(group.stream())),
                _ => {}
            }
        }
        names
    }

    /// Checks owned StateFlow capture, static helper futures, and watch-specific remote dispatch.
    #[test]
    fn owned_state_flow_uses_static_watch_helpers_and_watch_routing() {
        let methods = expanded_methods(syn::parse_quote! {
            pub fn sample(&mut self, chat_id: String)
                -> impl std::future::Future<Output = StateFlow<String>> + 'static {
                unimplemented!()
            }
        }, false);
        let helpers = protocol_helpers(&methods);
        assert_eq!(helpers.len(), 2);
        for helper in helpers {
            assert!(helper.sig.asyncness.is_none());
            assert!(owned_future_output(&helper.sig.output).is_some());
            let [syn::Stmt::Local(capture), syn::Stmt::Expr(syn::Expr::Async(poll), None)] = helper.block.stmts.as_slice()
                else { panic!("capture must precede the returned async block") };
            let expected: syn::Stmt = syn::parse_quote! {
                let pending = (|| -> Result<_, operit_link::CoreLinkError> {
                    let mut args = operit_rslink_runtime::object_args(request.args.clone())?;
                    let chat_id: String = operit_rslink_runtime::decode_core_arg(&mut args, stringify!(chat_id))?;
                    Ok(self.__operit_core_local_sample(chat_id))
                })();
            };
            assert_eq!(capture.to_token_stream().to_string(), expected.to_token_stream().to_string());
            let names = identifiers(poll.to_token_stream());
            assert!(!names.contains("self"));
            assert!(names.contains("pending"));
            assert!(names.contains("await"));
        }
        let wrapper = methods.iter().find(|method| method.sig.ident == "sample").unwrap();
        let names = identifiers(wrapper.block.to_token_stream());
        for name in ["shouldRouteWatch", "shouldUseLocalWatchSource", "core_route_state_flow", "core_route_state_flow_with_local_source"] {
            assert!(names.contains(name), "missing watch dispatch: {name}");
        }
        assert!(!names.contains("core_route_call_response"));
    }
}
