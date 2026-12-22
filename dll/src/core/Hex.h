#pragma once
#include <cstddef>
#include <cstdint>
#include <optional>
#include <string>
#include <string_view>
#include <vector>

namespace ts2mp {
    std::string ToHex(const uint8_t* data, size_t n);
    std::optional<std::vector<uint8_t>> FromHex(std::string_view hex);
}
