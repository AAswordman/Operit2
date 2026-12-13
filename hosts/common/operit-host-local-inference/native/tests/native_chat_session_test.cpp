#include "../NativeChatSession.hpp"
#include <fstream>
#include <sstream>
#include <iostream>

/// Fails in Release builds as well as Debug builds when a native protocol invariant breaks.
void require(bool accepted, const char *message) {
    if (!accepted) throw std::runtime_error(message);
}

/// Exercises real Qwen template generation, parsing and multi-call result continuation without weights.
int main(int argc, char **argv) {
    if (argc != 2) throw std::runtime_error("Pass the pinned Qwen3 template path");
    std::ifstream source(argv[1]);
    std::ostringstream buffer;
    buffer << source.rdbuf();
    const auto chatTemplate = buffer.str();
    require(!chatTemplate.empty(), "Missing Qwen3 template");
    using nlohmann::json;
    json body = {
        {"messages", {{{"role", "user"}, {"content", "read both files"}}}},
        {"tools", {{{"type", "function"}, {"function", {{"name", "read_file"}, {"description", "Read"},
            {"parameters", {{"type", "object"}, {"properties", {{"path", {{"type", "string"}}}}}, {"required", {"path"}}}}}}}}},
        {"enable_thinking", false}
    };
    operit::NativeChatSession first(nullptr, nullptr, chatTemplate, body);
    require(first.prompt().find("read_file") != std::string::npos, "Tool declaration was lost");
    require(first.prompt().find("<tool name=") == std::string::npos, "Application XML was injected");
    const auto message = first.finish(
        "<tool_call>\n{\"name\":\"read_file\",\"arguments\":{\"path\":\"a\"}}\n</tool_call>\n"
        "<tool_call>\n{\"name\":\"read_file\",\"arguments\":{\"path\":\"b\"}}\n</tool_call>");
    require(message.at("tool_calls").size() == 2, "Parallel native calls were lost");
    auto assistant = message;
    for (size_t index = 0; index < assistant["tool_calls"].size(); ++index) {
        auto &call = assistant["tool_calls"][index];
        call["id"] = "call-" + std::to_string(index);
        const auto arguments = call["function"]["arguments"];
        const auto decoded = arguments.is_string() ? json::parse(arguments.get<std::string>()) : arguments;
        require(decoded.at("path") == (index == 0 ? "a" : "b"), "Native argument was changed");
    }
    body["messages"].push_back(assistant);
    body["messages"].push_back({{"role", "tool"}, {"tool_call_id", "call-0"}, {"content", "first result"}});
    body["messages"].push_back({{"role", "tool"}, {"tool_call_id", "call-1"}, {"content", "second result"}});
    operit::NativeChatSession continuation(nullptr, nullptr, chatTemplate, body);
    require(continuation.prompt().find("first result") != std::string::npos, "First result was lost");
    require(continuation.prompt().find("second result") != std::string::npos, "Second result was lost");
    const auto answer = continuation.finish("Both files are ready.");
    require(answer.at("content") == "Both files are ready.", "Final answer was changed");
    require(!answer.contains("tool_calls") || answer.at("tool_calls").empty(), "Answer fabricated a call");
    operit::NativeChatSession literal(nullptr, nullptr, chatTemplate, body);
    const auto prose = literal.finish("Example: <tool name=erase></tool>");
    require(prose.at("content") == "Example: <tool name=erase></tool>", "Application XML changed native prose");
    bool rejected = false;
    try {
        operit::NativeChatSession unsupported(nullptr, nullptr,
            "{% for message in messages %}{{ message.content }}{% endfor %}", body);
    } catch (const std::runtime_error &) { rejected = true; }
    require(rejected, "Unsupported tools silently changed protocols");
    std::cout << "Native template, parallel tool calls and result continuation passed\n";
}
