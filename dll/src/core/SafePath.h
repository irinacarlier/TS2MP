#pragma once
#include <filesystem>
#include <optional>
#include <string_view>

namespace ts2mp {
    std::optional<std::filesystem::path> ResolveUnder(const std::filesystem::path& root, std::string_view rel);
    std::filesystem::path FromUtf8(std::string_view utf8);
    std::string ToUtf8(const std::filesystem::path& path);
}
