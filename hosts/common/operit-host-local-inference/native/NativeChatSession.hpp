#pragma once

#include "chat.h"
#include <nlohmann/json.hpp>
#include <memory>
#include <stdexcept>

namespace operit {
/// Uses the inference engine's model template and parser for native function calling.
class NativeChatSession {
    common_chat_templates_ptr templates;
    std::unique_ptr<common_chat_session> session;
    const llama_vocab *vocabulary;

public:
    /// Preserves complete messages, tool schemas and thinking controls at the template boundary.
    NativeChatSession(const llama_model *model, const llama_vocab *vocab,
                      const std::string &chatTemplate, const nlohmann::json &body,
                      const std::string &bos = "", const std::string &eos = "") : vocabulary(vocab) {
        templates = common_chat_templates_init(model, chatTemplate, bos, eos);
        common_chat_templates_inputs inputs;
        inputs.messages = common_chat_msgs_parse_oaicompat(common_json::parse(body.at("messages").dump()));
        inputs.tools = common_chat_tools_parse_oaicompat(common_json::parse(body.value("tools", nlohmann::json::array()).dump()));
        bool hasCalls = false;
        for (const auto &message : inputs.messages) {
            hasCalls = hasCalls || !message.tool_calls.empty() || message.role == "tool";
        }
        const auto caps = common_chat_templates_get_caps(templates.get());
        if ((!inputs.tools.empty() || hasCalls)
            && (!caps.at("supports_tools").get<bool>() || !caps.at("supports_tool_calls").get<bool>())) {
            throw std::runtime_error("This model's chat template does not support native tools; select XML compatibility in the model's tool-call setting");
        }
        inputs.enable_thinking = body.value("enable_thinking", false);
        inputs.reasoning_format = COMMON_REASONING_FORMAT_DEEPSEEK;
        inputs.parallel_tool_calls = caps.at("supports_parallel_tool_calls").get<bool>();
        inputs.chat_template_kwargs["enable_thinking"] = nlohmann::json(inputs.enable_thinking).dump();
        if (body.contains("reasoning_effort")) {
            inputs.chat_template_kwargs["reasoning_effort"] = body.at("reasoning_effort").dump();
        }
        session = std::make_unique<common_chat_session>(templates.get(), vocab, inputs);
    }

    /// Returns the model-native prompt, including definitions and previous tool turns.
    std::string prompt() const { return session->prompt().str(); }

    /// Applies the same grammar and preserved tokens used by the engine's native chat mode.
    void applySampling(common_params_sampling &sampling) const { session->apply_sampling(sampling); }

    /// Returns template-declared stop strings without hiding parser delimiters from the engine.
    const std::vector<std::string> &stops() const { return session->additional_stops(); }

    /// Parses a new safe prefix using the same template as final tool decoding.
    const common_chat_msg &feed(const std::string &chunk) {
        return session->feed(vocabulary ? common_chat_input_tokenize(vocabulary, chunk) : common_chat_input(chunk));
    }

    /// Decodes model-native syntax into an OpenAI-shaped assistant message exactly once.
    nlohmann::json finish(const std::string &output) {
        const auto input = vocabulary ? common_chat_input_tokenize(vocabulary, output) : common_chat_input(output);
        return nlohmann::json::parse(session->finish(input).to_json_oaicompat().dump());
    }
};
} // namespace operit
