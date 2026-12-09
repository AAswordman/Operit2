cmake_minimum_required(VERSION 3.17)
set(PROJECT_NAME "fvp")
project(${PROJECT_NAME} LANGUAGES CXX)
set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

# OpenHarmony's SDK Clang may not discover its bundled libc++ headers on Windows.
if(CMAKE_SYSTEM_NAME STREQUAL "OHOS")
  get_filename_component(OHOS_LLVM_DIR "${CMAKE_CXX_COMPILER}" DIRECTORY)
  get_filename_component(OHOS_LLVM_DIR "${OHOS_LLVM_DIR}" DIRECTORY)
  set(OHOS_CXX_HEADERS "${OHOS_LLVM_DIR}/include/c++/v1")
  file(READ "${OHOS_CXX_HEADERS}/__config_site" OHOS_CXX_CONFIG)
  string(REPLACE "#define _LIBCPP_ABI_NAMESPACE __1" "#define _LIBCPP_ABI_NAMESPACE __n1" OHOS_CXX_CONFIG "${OHOS_CXX_CONFIG}")
  file(MAKE_DIRECTORY "${CMAKE_CURRENT_BINARY_DIR}/ohos-cxx")
  file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/ohos-cxx/__config_site" "${OHOS_CXX_CONFIG}")
  include_directories(BEFORE SYSTEM "${CMAKE_CURRENT_BINARY_DIR}/ohos-cxx" "${OHOS_CXX_HEADERS}")
  add_compile_options(-include "${CMAKE_CURRENT_BINARY_DIR}/ohos-cxx/__config_site")
  link_directories("${OHOS_LLVM_DIR}/lib/aarch64-linux-ohos")
endif()

# This value is used when generating builds using this plugin, so it must
# not be changed.
set(PLUGIN_NAME "fvp_plugin")

add_library(${PLUGIN_NAME} SHARED
  "fvp_plugin.cpp"
  ../../../../lib/src/callbacks.cpp
  ../../../../lib/src/live_decoder.cpp
)

set_target_properties(${PLUGIN_NAME} PROPERTIES
  CXX_VISIBILITY_PRESET hidden
  OUTPUT_NAME "fvp")
target_include_directories(${PLUGIN_NAME} INTERFACE
  "${CMAKE_CURRENT_SOURCE_DIR}/include")

target_compile_options(${PLUGIN_NAME} PRIVATE -fno-rtti -fno-exceptions -ffunction-sections -fdata-sections)
target_link_options(${PLUGIN_NAME} PRIVATE -Wl,--gc-sections)

target_link_libraries(${PLUGIN_NAME} PRIVATE
  libace_napi.z.so
  libace_ndk.z.so
  libnative_window.so
  librawfile.z.so
  libnative_media_codecbase.so
  libnative_media_vdec.so
  libnative_media_core.so
)

include(../../../../cmake/deps.cmake)
fvp_setup_deps()
target_link_libraries(${PLUGIN_NAME} PRIVATE mdk c++)
