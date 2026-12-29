#![allow(non_snake_case)]

#[cfg(feature = "javascript")]
mod javascript_engine;
mod javascript_interrupt;
pub use javascript_interrupt::JavaScriptInterrupt;
mod javascript_runtime;
#[cfg(feature = "javascript")]
mod javascript_values;
mod runtime_event_scheduler;
mod runtime_task_scheduler;
mod task_executor;
mod task_poll_monitor;
mod performance;
mod terminal_command;

#[cfg(feature = "javascript")]
pub use javascript_runtime::JavaScriptRuntimeHost as NativeHostJavaScriptRuntimeHost;
pub use javascript_runtime::{HostJavaScriptRuntimeFactory, JavaScriptRuntimeHost};
pub use runtime_event_scheduler::NativeHostRuntimeEventSchedulerHost;
pub use runtime_task_scheduler::NativeHostRuntimeTaskSchedulerHost;
pub use terminal_command::{runTerminalCommandSynchronously, waitForTerminalPrompt};

#[cfg(feature = "esp32-compat")]
mod stack_budget;
#[cfg(feature = "esp32-compat")]
pub use stack_budget::withStackBudget;

mod local_task_scheduler;
pub use local_task_scheduler::{
    LocalHostRuntimeTaskSchedulerHost, DEVICE_ASYNC_STACK_BYTES, DEVICE_BLOCKING_STACK_BYTES,
};

mod task_handle;
#[cfg(unix)]
mod fd_io;
#[cfg(unix)]
pub use fd_io::{scheduleNativeFdReader, NativeFdReader, NativeFdWriter};
pub use task_handle::{
    runNativeBlockingOperation, scheduleNativeBlockingTask, scheduleNativeServiceTask, scheduleNativeServiceTasks,
    NativeTaskHandle,
};
