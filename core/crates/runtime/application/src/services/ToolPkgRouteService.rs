use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_tools::tools::packTool::ToolPkgRouteRuntime;
use serde_json::json;

/// Serves Space-owned plugin methods over the standard Core Link routes.
pub struct ToolPkgRouteService {
    handler: AIToolHandler,
}

impl ToolPkgRouteService {
    /// Captures the runtime tool handler for plugin execution.
    #[operit_route_macros::operit_core_internal]
    pub fn getInstance(handler: &AIToolHandler) -> Self {
        Self {
            handler: handler.clone(),
        }
    }

    /// Executes a decorated plugin method through the ordinary Binding route catalog.
    #[operit_route_macros::operit_core_route(binding = bindingKey, permission = "target:runtime.execute")]
    #[operit_route_macros::operit_core_internal]
    pub fn callToolPkgRoute(
        &self,
        bindingKey: String,
        packageName: String,
        methodName: String,
        arguments: Vec<serde_json::Value>
    ) -> impl std::future::Future<Output = Result<serde_json::Value, String>> + 'static {
        ToolPkgRouteRuntime::invoke(self.handler.clone(), packageName, json!({
            "op": "call",
            "bindingKey": bindingKey,
            "methodName": methodName,
            "arguments": arguments,
        }))
    }

    /// Invokes an explicitly device-addressed plugin method on its Space installation.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    #[operit_route_macros::operit_core_internal]
    pub fn callToolPkgOnNode(
        &self,
        targetNodeId: String,
        packageName: String,
        methodName: String,
        arguments: Vec<serde_json::Value>
    ) -> impl std::future::Future<Output = Result<serde_json::Value, String>> + 'static {
        ToolPkgRouteRuntime::invoke(self.handler.clone(), packageName, json!({
            "op": "call",
            "targetNodeId": targetNodeId,
            "methodName": methodName,
            "arguments": arguments,
        }))
    }

    /// Returns a captured Core stream for a decorated plugin async generator.
    #[operit_route_macros::operit_core_route(binding = bindingKey)]
    #[operit_route_macros::operit_core_internal]
    pub fn watchToolPkgRoute(
        &self,
        bindingKey: String,
        packageName: String,
        methodName: String,
        arguments: Vec<serde_json::Value>
    ) -> impl std::future::Future<Output = Result<operit_link::CoreStream<serde_json::Value>, String>> + 'static {
        let handler = self.handler.clone();
        async move {
            ToolPkgRouteRuntime::requireSpacePackage(&handler, &packageName).await?;
            Ok(ToolPkgRouteRuntime::stream(
                handler, packageName, bindingKey, methodName, arguments,
            ))
        }
    }

    /// Consumes a typed ReverseStream in the decorated plugin's owning runtime.
    #[operit_route_macros::operit_core_route(binding = bindingKey, permission = "target:runtime.execute")]
    #[operit_route_macros::operit_core_internal]
    pub fn pushToolPkgRoute(
        &self,
        bindingKey: String,
        packageName: String,
        methodName: String,
        arguments: Vec<serde_json::Value>,
        inputIndex: usize,
        input: operit_util::stream::ReverseStream::ReverseStream<serde_json::Value>
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        ToolPkgRouteRuntime::consume(self.handler.clone(), packageName, json!({
            "op": "pushOpen",
            "bindingKey": bindingKey,
            "methodName": methodName,
            "arguments": arguments,
            "inputIndex": inputIndex,
        }), input)
    }
}
