cmake_minimum_required(VERSION 3.13)
project(runner LANGUAGES CXX)

# Define the application target. To change its name, change BINARY_NAME in the
# top-level CMakeLists.txt, not the value here, or `flutter run` will no longer
# work.
#
# Any new source files that you add to the application should be added here.
add_executable(${BINARY_NAME}
  "app_visibility.cc"
  "crash_channel.cc"
  "main.cc"
  "my_application.cc"
  "operit_runtime_channel.cc"
  "window_chrome.cc"
  "${FLUTTER_MANAGED_DIR}/generated_plugin_registrant.cc"
)

# Apply the standard set of build settings. This can be removed for applications
# that need different build settings.
apply_standard_settings(${BINARY_NAME})

# Add preprocessor definitions for the application ID.
add_definitions(-DAPPLICATION_ID="${APPLICATION_ID}")
target_compile_definitions(${BINARY_NAME} PRIVATE "$<$<CONFIG:Debug>:OPERIT_DEBUG_VARIANT>")

# Add dependency libraries. Add any application-specific dependencies here.
target_link_libraries(${BINARY_NAME} PRIVATE flutter)
target_link_libraries(${BINARY_NAME} PRIVATE PkgConfig::GTK)
target_link_libraries(${BINARY_NAME} PRIVATE ${CMAKE_DL_LIBS})

target_include_directories(${BINARY_NAME} PRIVATE "${CMAKE_SOURCE_DIR}")

set(OPERIT_REPO_ROOT "${CMAKE_CURRENT_SOURCE_DIR}/../../../../../")
add_subdirectory("${OPERIT_REPO_ROOT}/hosts/linux/native" "${CMAKE_CURRENT_BINARY_DIR}/linux-ui")
add_dependencies(${BINARY_NAME} operit-linux-ui-provider)
add_subdirectory("${OPERIT_REPO_ROOT}/hosts/desktop-cli-launcher"
  "${CMAKE_CURRENT_BINARY_DIR}/desktop-cli-launcher")
set(OPERIT_PLUGIN_SYNC_PYTHON "${OPERIT_REPO_ROOT}/.venv/bin/python")
set(OPERIT_PLUGIN_SYNC_SCRIPT "${OPERIT_REPO_ROOT}/plugins/tools/sync_plugin_packages.py")
add_custom_target(sync_operit_plugins ALL
  COMMAND "${OPERIT_PLUGIN_SYNC_PYTHON}" "${OPERIT_PLUGIN_SYNC_SCRIPT}" --source runtime --no-hot-reload --flutter-assets
  WORKING_DIRECTORY "${OPERIT_REPO_ROOT}"
)

set(OPERIT_FLUTTER_BRIDGE_CRATE "${CMAKE_CURRENT_SOURCE_DIR}/../../../native/operit-flutter-bridge")
add_custom_target(operit_flutter_bridge ALL
  COMMAND "${OPERIT_PLUGIN_SYNC_PYTHON}" "${OPERIT_REPO_ROOT}/tools/build_scripts/cargo_build.py"
    cargo build --manifest-path "${OPERIT_FLUTTER_BRIDGE_CRATE}/Cargo.toml" --features desktop-cli $<$<NOT:$<CONFIG:Debug>>:--release>
  WORKING_DIRECTORY "${OPERIT_FLUTTER_BRIDGE_CRATE}"
)
add_dependencies(operit_flutter_bridge sync_operit_plugins)
add_dependencies(${BINARY_NAME} operit_flutter_bridge)
