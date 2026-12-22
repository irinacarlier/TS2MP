#pragma once
#include <cstdint>
#include <filesystem>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace ts2mp {
    struct Endpoint {
        std::string host;
        uint16_t port = 0;
    };

    struct Handoff {
        Endpoint server;
        std::string nickname;
        std::vector<int> disabledPacks;
        std::string launcherVersion;
        std::string password;
    };

    enum class HandoffStatus { Missing, Ignored, BadServer, BadNickname, Ok };

    struct HandoffResult {
        HandoffStatus status = HandoffStatus::Missing;
        Handoff value;
        std::string rawServer;
    };

    std::optional<Endpoint> ParseEndpoint(std::string_view text);
    HandoffResult ParseHandoff(std::string_view utf8);
    HandoffResult LoadAndDeleteHandoff(const std::filesystem::path& file);
}
