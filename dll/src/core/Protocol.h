#pragma once
#include <array>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <variant>
#include <vector>

namespace ts2mp {
    struct Hello {
        int protocol = 2;
        std::string nickname, modVersion, modSha256, gameVersion, launcherVersion, key, password;
        std::vector<int> packs;
    };
    struct Welcome { std::string serverName; };
    struct Kick { std::string reason, text; };
    struct ManifestEntry {
        std::string path;
        uint64_t size = 0;
        std::string sha256;
    };
    struct Manifest { std::vector<ManifestEntry> files; };
    struct GetItem {
        uint32_t id = 0;
        std::string path;
    };
    struct FileError {
        uint32_t id = 0;
        std::string reason;
    };
    struct Challenge { std::array<uint8_t, 32> nonce{}; };
    struct Ping {};
    struct Pong {};
    struct UnknownMessage { std::string type; };

    using ServerMessage = std::variant<Welcome, Kick, Manifest, FileError, Challenge, Ping, Pong, UnknownMessage>;

    std::string EncodeHello(const Hello& hello);
    std::string EncodeGet(const std::vector<GetItem>& items);
    std::string EncodeProof(const std::string& signatureHex);
    std::string EncodeSimple(std::string_view type);
    std::optional<ServerMessage> ParseServerMessage(std::string_view json);
}
