cmake_minimum_required(VERSION 3.14)
project(operit_desktop_cli LANGUAGES CXX)

# Keep the console entry point independent of Rust, Flutter, and Core libraries.
add_executable(operit2-cli main.cpp)
target_compile_features(operit2-cli PRIVATE cxx_std_17)
if(WIN32)
  target_compile_definitions(operit2-cli PRIVATE NOMINMAX UNICODE _UNICODE)
  target_link_libraries(operit2-cli PRIVATE shell32)
else()
  target_link_libraries(operit2-cli PRIVATE ${CMAKE_DL_LIBS})
endif()

# Every launcher has an explicit App binding, including the bundled launcher.
file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/operit2-cli.runtime" ".\n")
add_custom_command(TARGET operit2-cli POST_BUILD
  COMMAND "${CMAKE_COMMAND}" -E copy_if_different
    "${CMAKE_CURRENT_BINARY_DIR}/operit2-cli.runtime"
    "$<TARGET_FILE_DIR:operit2-cli>/operit2-cli.runtime")
