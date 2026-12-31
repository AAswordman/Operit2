# Removes MNN's unconditional Linux -D__STRICT_ANSI__ flag from its fetched
# CMakeLists.txt. The flag is applied on top of a gnu C++ dialect, where
# __GLIBCXX_TYPE_INT_N_0 is already defined; GCC 16's libstdc++ additionally
# provides the __int128 std specializations in strict mode, so both branches
# fire and every MNN translation unit fails with redefinition errors.
# Runs inside the fetched MNN source directory (FetchContent PATCH_COMMAND).
if(NOT EXISTS "CMakeLists.txt")
    message(FATAL_ERROR "PatchMnnBuild must run inside the fetched MNN source directory")
endif()
file(READ "CMakeLists.txt" mnnListsContent)
set(strictAnsiLine [==[set(CMAKE_CXX_FLAGS "${CMAKE_CXX_FLAGS} -D__STRICT_ANSI__")]==])
string(FIND "${mnnListsContent}" "${strictAnsiLine}" strictAnsiOffset)
if(strictAnsiOffset EQUAL -1)
    message(STATUS "MNN CMakeLists has no -D__STRICT_ANSI__ flag; nothing to patch")
else()
    string(REPLACE "${strictAnsiLine}" "" mnnListsContent "${mnnListsContent}")
    file(WRITE "CMakeLists.txt" "${mnnListsContent}")
    message(STATUS "Removed MNN Linux -D__STRICT_ANSI__ flag")
endif()

# The parent build enables /utf-8. MNN repeats the same option by assigning it
# to both C and C++ flags, which CMake expands into incompatible
# /source-charset:utf-8 and /utf-8 arguments under MSVC. Older MNN releases
# used /utf-8 here while newer ones spell out /source-charset:utf-8.
file(READ "CMakeLists.txt" mnnListsContent)
string(REPLACE [==[set(CMAKE_C_FLAGS "${CMAKE_CXX_FLAGS} /utf-8")]==] "" mnnListsContent "${mnnListsContent}")
string(REPLACE [==[set(CMAKE_CXX_FLAGS "${CMAKE_CXX_FLAGS} /utf-8")]==] "" mnnListsContent "${mnnListsContent}")
string(REPLACE [==[set(CMAKE_C_FLAGS "${CMAKE_CXX_FLAGS} /source-charset:utf-8")]==] "" mnnListsContent "${mnnListsContent}")
string(REPLACE [==[set(CMAKE_CXX_FLAGS "${CMAKE_CXX_FLAGS} /source-charset:utf-8")]==] "" mnnListsContent "${mnnListsContent}")
file(WRITE "CMakeLists.txt" "${mnnListsContent}")

# Include the standard declarations used by MNN's DFlash implementation.
set(dflashSource "transformers/llm/engine/src/speculative_decoding/dflash.cpp")
file(READ "${dflashSource}" dflashContent)
string(REPLACE "#include <cmath>\n" "" dflashContent "${dflashContent}")
string(REPLACE "#include \"generate.hpp\"" "#include <cmath>\n#include \"generate.hpp\"" dflashContent "${dflashContent}")
file(WRITE "${dflashSource}" "${dflashContent}")

# Expose the effective tokenizer template so native tool handling preserves the
# template embedded in tokenizer.txt as well as explicit model configuration.
set(llmHeader "transformers/llm/engine/include/llm/llm.hpp")
file(READ "${llmHeader}" llmHeaderContent)
if(NOT llmHeaderContent MATCHES "chat_template_config\\(\\)")
string(REPLACE "    std::string dump_config();"
    "    std::string dump_config();\n    // Returns effective model template metadata for native chat adapters.\n    std::string chat_template_config() const;"
    llmHeaderContent "${llmHeaderContent}")
file(WRITE "${llmHeader}" "${llmHeaderContent}")
endif()
set(tokenizerHeader "transformers/llm/engine/src/tokenizer/tokenizer.hpp")
file(READ "${tokenizerHeader}" tokenizerHeaderContent)
if(NOT tokenizerHeaderContent MATCHES "chat_template_bos\\(\\)")
string(REPLACE "    const std::string& chat_template_eos() const { return chat_template_eos_; }"
    "    const std::string& chat_template_eos() const { return chat_template_eos_; }\n    // Returns the tokenizer's model-native beginning token.\n    const std::string& chat_template_bos() const { return chat_template_bos_; }"
    tokenizerHeaderContent "${tokenizerHeaderContent}")
file(WRITE "${tokenizerHeader}" "${tokenizerHeaderContent}")
endif()
set(llmSource "transformers/llm/engine/src/llm.cpp")
file(READ "${llmSource}" llmSourceContent)
# MNN 3.6.1's ujson initializer lists store each [key, value] pair as the value.
# Replace the generated accessor in cached sources as well as fresh downloads.
string(REGEX REPLACE
    "// Returns the loaded tokenizer's effective native chat template\\.\nstd::string Llm::chat_template_config\\(\\) const \\{\n(    [^\n]*\n)+\\}\n\n"
    "" llmSourceContent "${llmSourceContent}")
string(REPLACE "std::string Llm::dump_config() {" [=[// Returns the loaded tokenizer's effective native chat template.
std::string Llm::chat_template_config() const {
    auto config = ujson::json::object();
    config["chat_template"] = mTokenizer->chat_template();
    config["bos"] = mTokenizer->chat_template_bos();
    config["eos"] = mTokenizer->chat_template_eos();
    return config.dump();
}

std::string Llm::dump_config() {]=] llmSourceContent "${llmSourceContent}")
file(WRITE "${llmSource}" "${llmSourceContent}")
