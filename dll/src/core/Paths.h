#pragma once
#include <cstdint>
#include <filesystem>
#include <string_view>

namespace ts2mp::paths {
    std::filesystem::path AppData();
    std::filesystem::path ServerDir(std::string_view host, uint16_t port);
}
