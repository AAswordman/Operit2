cmake_minimum_required(VERSION 3.14)
project(operit_desktop_cli LANGUAGES CXX)

# Both process roles load the same App library without linking another Core.
foreach(launcher IN ITEMS operit2-cli operit-core)
  add_executable(${launcher} main.cpp)
  target_compile_features(${launcher} PRIVATE cxx_std_17)
  target_compile_definitions(${launcher} PRIVATE
    OPERIT_DESKTOP_LAUNCHER="${launcher}${CMAKE_EXECUTABLE_SUFFIX}")
  if(WIN32)
    target_compile_definitions(${launcher} PRIVATE NOMINMAX UNICODE _UNICODE)
    target_link_libraries(${launcher} PRIVATE shell32)
    if(MSVC)
      # Gateway LocalSet polls Core on the launcher thread. Match native workers' stack reserve.
      target_link_options(${launcher} PRIVATE /STACK:16777216)
    endif()
  else()
    target_link_libraries(${launcher} PRIVATE ${CMAKE_DL_LIBS})
  endif()

  # Every launcher has an explicit App binding, including bundled launchers.
  file(WRITE "${CMAKE_CURRENT_BINARY_DIR}/${launcher}.runtime" ".\n")
  add_custom_command(TARGET ${launcher} POST_BUILD
    COMMAND "${CMAKE_COMMAND}" -E copy_if_different
      "${CMAKE_CURRENT_BINARY_DIR}/${launcher}.runtime"
      "$<TARGET_FILE_DIR:${launcher}>/${launcher}.runtime")
endforeach()
