# Removes MNN's unconditional Linux -D__STRICT_ANSI__ flag from its fetched
# CMakeLists.txt. The flag is applied on top of a gnu C++ dialect, where
# __GLIBCXX_TYPE_INT_N_0 is already defined; GCC 16's libstdc++ additionally
# provides the __int128 std specializations in strict mode, so both branches
# fire and every MNN translation unit fails with redefinition errors.
# Run in the MNN source directory before CMake reads its build rules.
if(NOT EXISTS "CMakeLists.txt")
    message(FATAL_ERROR "PatchMnnBuild must run inside the fetched MNN source directory")
endif()
file(READ "CMakeLists.txt" originalMnnLists)
set(strictAnsiLine [==[set(CMAKE_CXX_FLAGS "${CMAKE_CXX_FLAGS} -D__STRICT_ANSI__")]==])
string(REPLACE "${strictAnsiLine}" "" mnnListsContent "${originalMnnLists}")

# The parent supplies /utf-8. MNN 3.6.1 adds a conflicting source charset,
# and older Operit caches rewrote it to /utf-8. Match the literal flag
# assignments in both versions so C also keeps its own compiler flags.
foreach(language IN ITEMS C CXX)
    foreach(charset IN ITEMS /source-charset:utf-8 /utf-8)
        string(REPLACE "set(CMAKE_${language}_FLAGS \"\${CMAKE_CXX_FLAGS} ${charset}\")"
            "" mnnListsContent "${mnnListsContent}")
    endforeach()
endforeach()
if(NOT mnnListsContent STREQUAL originalMnnLists)
    file(WRITE "CMakeLists.txt" "${mnnListsContent}")
    message(STATUS "Patched MNN compiler flags")
endif()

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
