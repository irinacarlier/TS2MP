#include "core/Hex.h"

namespace ts2mp {
    namespace {
        int Nibble(char c)
        {
            if (c >= '0' && c <= '9') return c - '0';
            if (c >= 'a' && c <= 'f') return c - 'a' + 10;
            if (c >= 'A' && c <= 'F') return c - 'A' + 10;
            return -1;
        }
    }

    std::string ToHex(const uint8_t* data, size_t n)
    {
        static const char digits[] = "0123456789abcdef";
        std::string out(n * 2, '0');
        for (size_t i = 0; i < n; ++i) {
            out[2 * i] = digits[data[i] >> 4];
            out[2 * i + 1] = digits[data[i] & 0x0F];
        }
        return out;
    }

    std::optional<std::vector<uint8_t>> FromHex(std::string_view hex)
    {
        if (hex.size() % 2 != 0) return std::nullopt;
        std::vector<uint8_t> out(hex.size() / 2);
        for (size_t i = 0; i < out.size(); ++i) {
            int hi = Nibble(hex[2 * i]), lo = Nibble(hex[2 * i + 1]);
            if (hi < 0 || lo < 0) return std::nullopt;
            out[i] = static_cast<uint8_t>(hi << 4 | lo);
        }
        return out;
    }
}
