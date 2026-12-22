#pragma once
#include <filesystem>
#include <optional>
#include <string>
#include <string_view>
#include <vector>
#include <windows.h>

namespace ts2mp {
    struct Identity {
        std::string modVersion;
        std::string modSha256;
        std::string gameVersion;
        std::vector<int> packs;
    };

    std::vector<int> ParseEpPacks(std::wstring_view commandLine);
    std::optional<std::string> FileVersion3(const std::filesystem::path& file);
    std::optional<Identity> ReadIdentity(HMODULE self);
}
