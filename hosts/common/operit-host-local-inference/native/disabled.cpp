#include "operit_local_llm_export.h"
#include <cstdlib>
#include <cstring>

/// Reports the build's explicit lack of LLM engines through the stable C ABI.
extern "C" OPERIT_LOCAL_LLM_EXPORT char *operit_local_llm_generate(
    const char *, const char *, const char *, const char *,
    bool (*)(void *, bool, const char *, size_t), void *, bool (*)(void *), void *) noexcept {
    constexpr char error[] = "{\"error\":\"Local LLM engines were disabled when this application was built\"}";
    auto *output = static_cast<char *>(std::malloc(sizeof(error)));
    if (output) std::memcpy(output, error, sizeof(error));
    return output;
}

/// Releases response memory using the allocator that created it.
extern "C" OPERIT_LOCAL_LLM_EXPORT void operit_local_llm_free(char *text) noexcept {
    std::free(text);
}

/// Retains the unload contract without owning any engine state.
extern "C" OPERIT_LOCAL_LLM_EXPORT bool operit_local_llm_unload() noexcept { return true; }
