#include "operit_local_llm_export.h"
#if OPERIT_ENABLE_LLAMA || OPERIT_ENABLE_MNN
#include "NativeChatSession.hpp"
#include "unicode.h"
#endif
#if OPERIT_ENABLE_LLAMA
#include "llama.h"
#include "sampling.h"
#include "SparkChatTemplate.hpp"
#endif
#if OPERIT_ENABLE_MNN
#include "llm/llm.hpp"
#endif
#include <nlohmann/json.hpp>
#include <algorithm>
#include <atomic>
#include <cstdlib>
#include <cstring>
#include <memory>
#include <filesystem>
#include <fstream>
#include <sstream>
#include <mutex>
#include <stdexcept>
#include <string>
#include <vector>

using json = nlohmann::json;
using TokenCallback = bool (*)(void *, bool, const char *, size_t);
namespace {
/// Keeps the abort callback independent of optional token streaming.
struct Cancellation {
    bool (*requested)(void *);
    void *context;

    /// Stops native work at a safe point on the inference thread.
    void check() const {
        if (requested(context)) throw std::runtime_error("Local inference cancelled");
    }
};

/// Collects engine writes and publishes only complete UTF-8 outside possible stop sequences.
class TokenStream final : public std::streambuf {
    operit::NativeChatSession *chat;
    TokenCallback callback;
    Cancellation cancel;
    void *context;
    std::vector<std::string> stops;
    std::string output;
    size_t fed = 0, reasoning = 0, content = 0;
    bool stopped = false;

    /// Publishes only the newly parsed suffix, leaving tool arguments for final validation.
    void emit(bool thinking, const std::string &text, size_t &offset) {
        if (text.size() <= offset) return;
        if (!callback(context, thinking, text.data() + offset, text.size() - offset))
            throw std::runtime_error("Local token callback failed");
        offset = text.size();
    }

    /// Receives MNN's decoded token writes directly from its output stream.
    std::streamsize xsputn(const char *data, std::streamsize count) override {
        append(data, count);
        return count;
    }

    /// Preserves single-byte writes, including partial multibyte characters.
    int_type overflow(int_type value) override {
        if (!traits_type::eq_int_type(value, traits_type::eof())) {
            const char byte = traits_type::to_char_type(value);
            append(&byte, 1);
        }
        return traits_type::not_eof(value);
    }

public:
    /// Combines request stops and model template stops for both engines.
    TokenStream(const json &body, operit::NativeChatSession *chat, TokenCallback callback, void *context, Cancellation cancel)
        : chat(chat), callback(callback), cancel(cancel), context(context) {
        auto stop = body.value("stop", json::array());
        if (stop.is_string()) stop = json::array({stop});
        if (chat) for (const auto &item : chat->stops()) stop.push_back(item);
        if (stop.is_array()) for (const auto &item : stop) {
            if (item.is_string() && !item.get_ref<const std::string &>().empty()) stops.push_back(item.get<std::string>());
        }
    }

    /// Returns false when the engine should stop decoding.
    bool append(const char *data, size_t length) {
        cancel.check();
        if (stopped) return false;
        const auto previous = output.size();
        output.append(data, length);
        size_t safe = output.size();
        for (const auto &stop : stops) {
            const auto start = previous >= stop.size() ? previous - stop.size() + 1 : 0;
            const auto match = output.find(stop, start);
            if (match != std::string::npos) {
                output.resize(match);
                stopped = true;
                safe = std::min(safe, match);
            }
            for (size_t n = std::min(output.size(), stop.size() - 1); n > 0; --n) {
                if (output.compare(output.size() - n, n, stop, 0, n) == 0) {
                    safe = std::min(safe, output.size() - n);
                    break;
                }
            }
        }
        if (callback && safe > fed) {
            const auto chunk = output.substr(fed, safe - fed);
            if (!common_utf8_is_complete(chunk)) return !stopped;
            if (chat) {
                const auto &message = chat->feed(chunk);
                emit(true, message.reasoning_content, reasoning);
                emit(false, message.content, content);
            } else if (!callback(context, false, chunk.data(), chunk.size())) {
                throw std::runtime_error("Local token callback failed");
            }
            fed = safe;
        }
        return !stopped;
    }

    /// Finalizes the parser with only the unconsumed tail.
    json finish(json metadata) {
        json result = {{"text", output}, {"metadata", std::move(metadata)}};
        if (chat) result["message"] = chat->finish(output.substr(fed));
        else if (callback && fed < output.size()) emit(false, output, fed);
        return result;
    }
};

#if OPERIT_ENABLE_LLAMA
using Model = std::unique_ptr<llama_model, decltype(&llama_model_free)>;
using Context = std::unique_ptr<llama_context, decltype(&llama_free)>;
using Sampler = std::unique_ptr<common_sampler, decltype(&common_sampler_free)>;
#endif
// The async runtime orders requests. Reject concurrent direct ABI calls without waiting.
std::atomic_flag engine_busy = ATOMIC_FLAG_INIT;
struct EngineAccess {
    const bool acquired = !engine_busy.test_and_set(std::memory_order_acquire);

    /// Relinquishes the cache only after all request-local native objects are gone.
    ~EngineAccess() {
        if (acquired) engine_busy.clear(std::memory_order_release);
    }
};
std::string loaded_key;
#if OPERIT_ENABLE_LLAMA
Model llama_model_cache{nullptr, llama_model_free};
// The token list describes only positions already evaluated in this context.
struct LlamaHistory {
    Context context{nullptr, llama_free};
    std::vector<llama_token> tokens;
};
LlamaHistory llama_history;
#endif
#if OPERIT_ENABLE_MNN
std::unique_ptr<MNN::Transformer::Llm> mnn_cache;
#endif

/// Releases only caches belonging to engines included in this build.
void clear_models() {
#if OPERIT_ENABLE_LLAMA
    llama_history = {};
    llama_model_cache.reset();
#endif
#if OPERIT_ENABLE_MNN
    mnn_cache.reset();
#endif
}

std::string text_content(const json &message) {
    const auto &content = message.at("content");
    if (content.is_string()) return content.get<std::string>();
    if (content.is_null()) return "";
    std::string text;
    for (const auto &part : content) {
        if (part.value("type", "") != "text") throw std::runtime_error("Local text models do not support media input");
        text += part.at("text").get<std::string>();
    }
    return text;
}

#if OPERIT_ENABLE_LLAMA
/// Retains only an exact token prefix, leaving one input token to produce fresh logits.
int retain_llama_prefix(LlamaHistory &history, const std::vector<llama_token> &prompt) {
    if (!history.context) return 0;
    const auto match = std::mismatch(prompt.begin(), prompt.end() - 1,
                                     history.tokens.begin(), history.tokens.end());
    const int prefix = static_cast<int>(match.first - prompt.begin());
    if (match.second == history.tokens.end()) return prefix;

    auto memory = llama_get_memory(history.context.get());
    // Partial rewinds require a complete, token-addressable prefix. Recurrent and
    // sliding-window states may only represent the entire previous sequence.
    if (prefix > 0 && llama_memory_seq_pos_min(memory, 0) == 0 &&
        llama_memory_seq_rm(memory, 0, prefix, -1)) return prefix;
    llama_memory_clear(memory, true);
    return 0;
}

/// Grows a fixed-size context with just its live prefix, never holding two contexts at once.
void prepare_llama_context(Context &context, llama_model *model, const llama_context_params &params,
                           int prefix, Cancellation cancel) {
    if (context && llama_n_ctx(context.get()) >= params.n_ctx) {
        llama_set_abort_callback(context.get(), cancel.requested, cancel.context);
        return;
    }
    std::vector<uint8_t> state;
    if (prefix > 0) {
        state.resize(llama_state_seq_get_size(context.get(), 0));
        if (state.empty() || llama_state_seq_get_data(context.get(), state.data(), state.size(), 0) != state.size())
            throw std::runtime_error("llama.cpp could not save the cached prefix");
    }
    context.reset();
    cancel.check();
    context.reset(llama_init_from_model(model, params));
    cancel.check();
    if (!context) throw std::runtime_error("llama.cpp could not allocate the inference context");
    if (prefix > 0 && llama_state_seq_set_data(context.get(), state.data(), state.size(), 0) != state.size())
        throw std::runtime_error("llama.cpp could not restore the cached prefix");
}

/// Runs one GGUF request, including cancellable weight loading and CPU evaluation.
json llama_generate(const std::string &path, const json &messages, const json &body, const json &settings, TokenCallback callback, void *user, Cancellation cancel) {
    static std::once_flag init;
    std::call_once(init, [] { llama_backend_init(); });
    if (!llama_model_cache) {
        auto parameters = llama_model_default_params();
        parameters.n_gpu_layers = 0; // CPU backend is available on every supported native platform.
        parameters.load_mode = settings.value("llamaUseMmap", true) ? LLAMA_LOAD_MODE_MMAP : LLAMA_LOAD_MODE_NONE;
        parameters.progress_callback_user_data = &cancel;
        parameters.progress_callback = [](float, void *data) {
            const auto &stop = *static_cast<const Cancellation *>(data);
            return !stop.requested(stop.context);
        };
        llama_model_cache.reset(llama_model_load_from_file(path.c_str(), parameters));
        cancel.check();
        if (!llama_model_cache) throw std::runtime_error("llama.cpp could not load the GGUF model");
    }
    auto *model = llama_model_cache.get();
    const auto *vocab = llama_model_get_vocab(model);
    const bool nativeTools = body.value("native_tools", false);
    std::unique_ptr<operit::NativeChatSession> nativeChat;
    std::vector<std::string> roles, contents;
    for (const auto &message : messages) {
        roles.push_back(message.at("role").get<std::string>());
        contents.push_back(text_content(message));
    }
    std::vector<llama_chat_message> chat;
    for (size_t i = 0; i < roles.size(); ++i) chat.push_back({roles[i].c_str(), contents[i].c_str()});
    const char *chat_template = llama_model_chat_template(model, nullptr);
    if (!chat_template) throw std::runtime_error("GGUF model has no chat template; import an instruct/chat model");
    std::string prompt;
    if (nativeTools) {
        nativeChat = std::make_unique<operit::NativeChatSession>(model, vocab, "", body);
        prompt = nativeChat->prompt();
    } else if (operit::isSparkChatTemplate(chat_template)) {
        std::vector<operit::SparkChatMessage> sparkMessages;
        for (size_t i = 0; i < roles.size(); ++i) {
            const auto &message = messages[i];
            const auto reasoning = message.find("reasoning_content");
            sparkMessages.push_back({roles[i], contents[i],
                reasoning != message.end() && reasoning->is_string() ? reasoning->get<std::string>() : ""});
        }
        prompt = operit::formatSparkChatPrompt(sparkMessages,
            body.value("enable_thinking", false), body.value("reasoning_effort", std::string("high")));
    } else {
        int length = llama_chat_apply_template(chat_template, chat.data(), chat.size(), true, nullptr, 0);
        if (length < 0) throw std::runtime_error("llama.cpp does not support this model's chat template");
        std::vector<char> buffer(length + 1);
        length = llama_chat_apply_template(chat_template, chat.data(), chat.size(), true, buffer.data(), buffer.size());
        if (length < 0 || static_cast<size_t>(length) >= buffer.size()) throw std::runtime_error("Chat template formatting failed");
        prompt.assign(buffer.data(), length);
    }
    int count = llama_tokenize(vocab, prompt.data(), prompt.size(), nullptr, 0, true, true);
    if (count >= 0) throw std::runtime_error("Chat prompt tokenization failed");
    std::vector<llama_token> tokens(-count);
    count = llama_tokenize(vocab, prompt.data(), prompt.size(), tokens.data(), tokens.size(), true, true);
    if (count <= 0) throw std::runtime_error("Chat prompt is empty");
    const int maximum = body.value("max_tokens", 512);
    auto parameters = llama_context_default_params();
    const int limit = settings.value("llamaContextSize", 2048);
    if (count >= limit) throw std::runtime_error("Prompt exceeds the configured local context size");
    // Size the context to the prompt and reachable output, bounded by the saved limit.
    parameters.n_ctx = std::min(limit, count + maximum);
    parameters.abort_callback = cancel.requested;
    parameters.abort_callback_data = cancel.context;
    parameters.n_batch = settings.value("llamaBatchSize", 512);
    parameters.n_ubatch = settings.value("llamaUBatchSize", 512);
    parameters.n_threads = settings.value("llamaThreadCount", 4);
    parameters.n_threads_batch = parameters.n_threads;
    parameters.flash_attn_type = settings.value("llamaFlashAttention", false) ? LLAMA_FLASH_ATTN_TYPE_ENABLED : LLAMA_FLASH_ATTN_TYPE_DISABLED;
    parameters.kv_unified = settings.value("llamaKvUnified", true);
    parameters.offload_kqv = false;
    cancel.check();
    // Publish only completed turns. A failed or interrupted decode destroys its partial state.
    auto history = std::move(llama_history);
    auto &context = history.context;
    const int cached = retain_llama_prefix(history, tokens);
    prepare_llama_context(context, model, parameters, cached, cancel);
    const int batch = static_cast<int>(llama_n_batch(context.get()));
    int generated = 0;
    for (int offset = cached; offset < count;) {
        int size = std::min(count - offset, batch);
        const int status = llama_decode(context.get(), llama_batch_get_one(tokens.data() + offset, size));
        cancel.check();
        if (status) throw std::runtime_error("llama.cpp prompt evaluation failed");
        offset += size;
    }
    common_params_sampling sampling;
    sampling.temp = body.value("temperature", 0.7f);
    sampling.top_k = body.value("top_k", 40);
    sampling.top_p = body.value("top_p", 0.9f);
    sampling.seed = body.value("seed", LLAMA_DEFAULT_SEED);
    sampling.samplers = {COMMON_SAMPLER_TYPE_TOP_K, COMMON_SAMPLER_TYPE_TOP_P, COMMON_SAMPLER_TYPE_TEMPERATURE};
    if (nativeChat) nativeChat->applySampling(sampling);
    Sampler sampler(common_sampler_init(model, sampling), common_sampler_free);
    if (!sampler) throw std::runtime_error("llama.cpp could not initialize chat sampling");
    TokenStream stream(body, nativeChat.get(), callback, user, cancel);
    for (; generated < maximum && count + generated < limit;) {
        auto token = common_sampler_sample(sampler.get(), context.get(), -1);
        common_sampler_accept(sampler.get(), token, true);
        if (llama_vocab_is_eog(vocab, token)) break;
        std::vector<char> piece(256);
        int size = llama_token_to_piece(vocab, token, piece.data(), piece.size(), 0, nativeTools);
        if (size < 0) { piece.resize(-size); size = llama_token_to_piece(vocab, token, piece.data(), piece.size(), 0, nativeTools); }
        if (size < 0) throw std::runtime_error("Token decoding failed");
        ++generated;
        if (!stream.append(piece.data(), size) || generated == maximum || count + generated == limit) break;
        const int status = llama_decode(context.get(), llama_batch_get_one(&token, 1));
        cancel.check();
        if (status) throw std::runtime_error("llama.cpp token evaluation failed");
        tokens.push_back(token);
    }
    auto result = stream.finish({{"engine", "llama.cpp"}, {"inputTokens", count},
                                 {"cachedInputTokens", cached}, {"outputTokens", generated}});
    cancel.check();
    // Rust lends the cancellation callback and its data for one invocation only.
    llama_set_abort_callback(context.get(), nullptr, nullptr);
    history.tokens = std::move(tokens);
    llama_history = std::move(history);
    return result;
}

#endif
#if OPERIT_ENABLE_MNN
// MNN's loader can report success with missing embeddings. Validate the bundle
// before entering native loading and keep all generated caches on this device.
std::string prepare_mnn_config(const std::string &path, bool nativeTools) {
    namespace fs = std::filesystem;
    const auto root = fs::canonical(fs::path(path).parent_path());
    auto local_path = [&](const std::string &name, bool required) {
        const fs::path relative(name);
        if (relative.empty() || relative.is_absolute() || relative.has_root_name())
            throw std::runtime_error("MNN model paths must be relative to the installed bundle");
        for (const auto &part : relative) if (part == "..")
            throw std::runtime_error("MNN model path escapes its installed bundle");
        const auto resolved = fs::weakly_canonical(root / relative);
        const auto inside = resolved.lexically_relative(root);
        if (inside.empty() || *inside.begin() == "..")
            throw std::runtime_error("MNN model path escapes its installed bundle");
        if (required && (!fs::is_regular_file(resolved) || fs::file_size(resolved) == 0))
            throw std::runtime_error("MNN model file is missing or empty: " + name);
        return resolved;
    };
    auto read_json = [](const fs::path &file) {
        std::ifstream stream(file);
        if (!stream) throw std::runtime_error("Cannot read MNN configuration: " + file.string());
        auto value = json::parse(stream);
        if (!value.is_object()) throw std::runtime_error("MNN configuration must be an object");
        return value;
    };
    auto config = read_json(path);
    auto check_base = [](const json &value) {
        const auto base = value.value("base_dir", ".");
        if (base != "." && base != "./" && base != ".\\")
            throw std::runtime_error("MNN base_dir must refer to the installed bundle");
    };
    check_base(config);
    const auto model_config = read_json(local_path(config.value("llm_config", "llm_config.json"), true));
    check_base(model_config);
    config.update(model_config);
    if (config.value("is_visual", false) || config.value("is_audio", false) || config.value("has_talker", false))
        throw std::runtime_error("This local MNN provider supports text chat models");
    for (const auto &entry : {std::make_pair("llm_model", "llm.mnn"),
            std::make_pair("llm_weight", "llm.mnn.weight"), std::make_pair("tokenizer_file", "tokenizer.txt")})
        local_path(config.value(entry.first, entry.second), true);
    const auto tie = config.value("tie_embeddings", json());
    const bool tied = (tie.is_array() && tie.size() >= 5 && tie[0].is_number_integer() && tie[0].get<int64_t>() > 0)
        || (tie.is_object() && tie.value("weight_offset", int64_t(0)) > 0);
    if (!tied) local_path(config.value("embedding_file", "embeddings_bf16.bin"), true);
    else if (config.contains("embedding_file")) local_path(config.at("embedding_file").get<std::string>(), false);
    // New MNN tokenizers no longer apply the legacy per-role templates.
    // Preserve those bundles by translating their templates to Jinja once.
    if (!nativeTools && (!config.contains("jinja") || !config["jinja"].contains("chat_template"))) {
        auto role_template = [&](const std::string &key, const std::string &fallback, bool prefix_only) {
            const auto text = config.value(key, fallback);
            const auto split = text.find("%s");
            if (split == std::string::npos) throw std::runtime_error("MNN role template requires a %s placeholder");
            const auto prefix = json(text.substr(0, split)).dump();
            if (prefix_only) return "{{ " + prefix + " }}";
            return "{{ " + prefix + " + message['content'] + " + json(text.substr(split + 2)).dump() + " }}";
        };
        std::string chat_template = "{% for message in messages %}{% if message['role'] == 'system' %}";
        chat_template += role_template("system_prompt_template", "<|im_start|>system\n%s<|im_end|>\n", false);
        chat_template += "{% elif message['role'] == 'assistant' %}";
        chat_template += role_template("assistant_prompt_template", "<|im_start|>assistant\n%s<|im_end|>\n", false);
        chat_template += "{% else %}";
        chat_template += role_template("user_prompt_template", "<|im_start|>user\n%s<|im_end|>\n", false);
        chat_template += "{% endif %}{% endfor %}{% if add_generation_prompt %}";
        chat_template += role_template("assistant_prompt_template", "<|im_start|>assistant\n%s<|im_end|>\n", true);
        chat_template += "{% endif %}";
        config["jinja"]["chat_template"] = chat_template;
    }
    // Flatten validated metadata into a private configuration. Remote repository
    // cache/base paths cannot redirect native writes outside this installation.
    const auto cache = local_path(".operit-runtime", false);
    fs::create_directories(cache);
    const auto runtime_config = local_path(".operit-runtime/config.json", false);
    const auto runtime_metadata = local_path(".operit-runtime/llm_config.json", false);
    config["base_dir"] = root.generic_string() + "/";
    config["llm_config"] = ".operit-runtime/llm_config.json";
    config["tmp_path"] = cache.generic_string();
    config["prefix_cache_path"] = cache.generic_string();
    config["backend_type"] = "cpu";
    config["use_mmap"] = false;
    config["use_cached_mmap"] = false;
    config["kvcache_mmap"] = false;
    config["reuse_kv"] = true;
    config["async"] = false;
    for (const auto &entry : {std::make_pair(runtime_metadata, std::string("{}")),
            std::make_pair(runtime_config, config.dump())}) {
        std::ofstream stream(entry.first, std::ios::trunc);
        if (!(stream << entry.second)) throw std::runtime_error("Cannot write local MNN runtime configuration");
    }
    return runtime_config.string();
}

/// MNN linear attention can extend its live state but cannot rewind to an arbitrary token.
size_t retain_mnn_prefix(MNN::Transformer::LlmContext &context, size_t evaluated,
                         const std::vector<int> &prompt) {
    if (!evaluated || evaluated >= prompt.size() || evaluated > context.history_tokens.size() ||
        evaluated != static_cast<size_t>(context.all_seq_len) ||
        !std::equal(prompt.begin(), prompt.begin() + evaluated, context.history_tokens.begin())) return 0;
    // A sampled stop token is in the sampler history but was never evaluated.
    context.history_tokens.resize(evaluated);
    return evaluated;
}

/// Checks for cancellation between MNN loading, prefill and token writes.
json mnn_generate(const std::string &path, const json &messages, const json &body, const json &settings, TokenCallback callback, void *user, Cancellation cancel) {
    json generation = {{"sampler_type", body.value("temperature", 0.7) <= 0 ? "greedy" : "mixed"},
        {"max_new_tokens", body.value("max_tokens", 512)}, {"temperature", body.value("temperature", 0.7)},
        {"top_p", body.value("top_p", 0.9)}, {"top_k", body.value("top_k", 40)},
        {"jinja", {{"context", {{"enable_thinking", body.value("enable_thinking", false)}}}}}};
    if (!mnn_cache) {
        mnn_cache.reset(MNN::Transformer::Llm::createLLM(prepare_mnn_config(path, body.value("native_tools", false))));
        if (!mnn_cache) throw std::runtime_error("MNN could not open the model configuration");
        json config = {{"backend_type", "cpu"}, {"thread_num", settings.value("mnnThreadCount", 4)}, {"async", false}};
        // MNN snapshots sampler options during load(), so apply them first.
        config.update(generation);
        if (!mnn_cache->set_config(config.dump()) || !mnn_cache->load()) { mnn_cache.reset(); throw std::runtime_error("MNN could not load the model"); }
    }
    cancel.check();
    if (!mnn_cache->set_config(generation.dump())) throw std::runtime_error("MNN rejected generation settings");
    std::unique_ptr<operit::NativeChatSession> nativeChat;
    std::string prompt;
    if (body.value("native_tools", false)) {
        const auto jinja = json::parse(mnn_cache->chat_template_config());
        if (jinja.at("chat_template").get_ref<const std::string &>().empty()) {
            throw std::runtime_error("MNN model has no native chat template; select XML compatibility in the model's tool-call setting");
        }
        nativeChat = std::make_unique<operit::NativeChatSession>(nullptr, nullptr,
            jinja.at("chat_template").get<std::string>(), body,
            jinja.value("bos", ""), jinja.value("eos", ""));
        prompt = nativeChat->prompt();
    } else {
        MNN::Transformer::ChatMessages chat;
        for (const auto &message : messages) chat.emplace_back(message.at("role").get<std::string>(), text_content(message));
        prompt = mnn_cache->apply_chat_template(chat);
    }
    const auto tokens = mnn_cache->tokenizer_encode(prompt);
    const int limit = settings.value("llamaContextSize", 2048);
    if (tokens.empty() || tokens.size() >= static_cast<size_t>(limit))
        throw std::runtime_error("Prompt exceeds the configured local context size or is empty");
    TokenStream stream(body, nativeChat.get(), callback, user, cancel);
    std::ostream sink(&stream);
    sink.exceptions(std::ios::badbit | std::ios::failbit);
    cancel.check();
    // Only publish a session after a complete decode and detach its borrowed output stream.
    auto session = std::move(mnn_cache);
    // The pinned MNN API exposes only a const view even for our exclusively owned session.
    auto *context = const_cast<MNN::Transformer::LlmContext *>(session->getContext());
    const size_t cached = retain_mnn_prefix(*context, session->getCurrentHistory(), tokens);
    if (!cached) session->reset();
    const int maximum = std::min(body.value("max_tokens", 512), limit - static_cast<int>(tokens.size()));
    session->response(std::vector<int>(tokens.begin() + cached, tokens.end()), &sink, "", maximum);
    cancel.check();
    if (context->status == MNN::Transformer::LlmStatus::INTERNAL_ERROR || context->status == MNN::Transformer::LlmStatus::NOT_LOADED || context->status == MNN::Transformer::LlmStatus::TIMEOUT)
        throw std::runtime_error("MNN generation failed");
    auto result = stream.finish({{"engine", "MNN"}, {"inputTokens", tokens.size()},
                                 {"cachedInputTokens", cached}, {"outputTokens", context->gen_seq_len}});
    cancel.check();
    session->generate_init(nullptr);
    mnn_cache = std::move(session);
    return result;
}

#endif
} // namespace

/// Generates one response and keeps C++ exception ownership inside the engine.
extern "C" OPERIT_LOCAL_LLM_EXPORT char *operit_local_llm_generate(
        const char *engine, const char *path, const char *request_json, const char *settings_json,
        TokenCallback callback, void *user, bool (*abort)(void *), void *abort_context) noexcept {
    EngineAccess access;
    json result;
    try {
        if (!access.acquired) throw std::runtime_error("Local inference engine is busy");
        const Cancellation cancel{abort, abort_context};
        cancel.check();
        const auto body = json::parse(request_json);
        const auto settings = json::parse(settings_json);
        std::string key = std::string(engine) + ":" + path + ":" + settings_json;
        if (std::strcmp(engine, "mnn") == 0) key += json({{"native_tools", body.value("native_tools", false)}, {"temperature", body.value("temperature", 0.7)},
            {"top_p", body.value("top_p", 0.9)}, {"top_k", body.value("top_k", 40)}}).dump();
        if (loaded_key != key) { clear_models(); loaded_key = key; }
        if (std::strcmp(engine, "llama-cpp") == 0) {
#if OPERIT_ENABLE_LLAMA
            result = llama_generate(path, body.at("messages"), body, settings, callback, user, cancel);
#else
            throw std::runtime_error("llama.cpp was disabled when this application was built");
#endif
        } else if (std::strcmp(engine, "mnn") == 0) {
#if OPERIT_ENABLE_MNN
            result = mnn_generate(path, body.at("messages"), body, settings, callback, user, cancel);
#else
            throw std::runtime_error("MNN was disabled when this application was built");
#endif
        }
        else throw std::runtime_error("Unknown local LLM engine");
        cancel.check();
    } catch (const std::exception &error) { result = {{"error", error.what()}}; }
    catch (...) { result = {{"error", "Native local inference failed"}}; }
    const auto text = result.dump(-1, ' ', false, json::error_handler_t::replace);
    auto *output = static_cast<char *>(std::malloc(text.size() + 1));
    if (output) std::memcpy(output, text.c_str(), text.size() + 1);
    return output;
}
/// Releases response storage in the same runtime that allocated it.
extern "C" OPERIT_LOCAL_LLM_EXPORT void operit_local_llm_free(char *text) noexcept { std::free(text); }
/// Releases the engine-owned model caches across the plain C boundary.
extern "C" OPERIT_LOCAL_LLM_EXPORT bool operit_local_llm_unload() noexcept {
    EngineAccess access;
    if (!access.acquired) return false;
    clear_models();
    loaded_key.clear();
    return true;
}
