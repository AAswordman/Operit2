cmake_minimum_required(VERSION 3.16)

project(operit_runtime_ohos)

set(OPERIT_OHOS_VROOT_ASSET_DIRECTORY "${CMAKE_CURRENT_LIST_DIR}/../resources/rawfile/ohos-linux")
set(OPERIT_OHOS_VROOT_REQUIRED_ARTIFACTS
  "${CMAKE_CURRENT_LIST_DIR}/../../../libs/${OHOS_ARCH}/liboperit_linux_terminal.so"
  "${OPERIT_OHOS_VROOT_ASSET_DIRECTORY}/rootfs.tar.gz"
  "${OPERIT_OHOS_VROOT_ASSET_DIRECTORY}/rootfs.tar.gz.sha256"
)

foreach(OPERIT_OHOS_VROOT_ARTIFACT IN LISTS OPERIT_OHOS_VROOT_REQUIRED_ARTIFACTS)
  if(NOT EXISTS "${OPERIT_OHOS_VROOT_ARTIFACT}")
    message(FATAL_ERROR "Missing required OpenHarmony Linux runtime artifact: ${OPERIT_OHOS_VROOT_ARTIFACT}")
  endif()
endforeach()

add_library(operit_runtime_ohos SHARED operit_runtime_ohos.cpp)

target_compile_features(operit_runtime_ohos PRIVATE cxx_std_17)
target_include_directories(
  operit_runtime_ohos
  PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/libcpp_ohos_abi"
    "${OHOS_SDK_NATIVE}/llvm/include/c++/v1"
)
target_link_libraries(
  operit_runtime_ohos
  PUBLIC
    libace_napi.z.so
    librawfile.z.so
    dl
    "${OHOS_SDK_NATIVE}/llvm/lib/${CMAKE_CXX_COMPILER_TARGET}/libc++_shared.so"
)
