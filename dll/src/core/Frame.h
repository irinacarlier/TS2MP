#pragma once
#include <cstddef>
#include <cstdint>
#include <string_view>
#include <vector>

namespace ts2mp {
    constexpr uint8_t kKindJson = 1, kKindData = 2;
    // kMaxJson holds the manifest: about 130 bytes a file.
    constexpr size_t kMaxJson = 4 * 1024 * 1024, kMaxData = 256 * 1024;

    struct Frame {
        uint8_t kind = 0;
        uint32_t fileId = 0;
        std::vector<uint8_t> payload;
    };

    std::vector<uint8_t> EncodeJsonFrame(std::string_view json);
    std::vector<uint8_t> EncodeDataFrame(uint32_t fileId, const uint8_t* data, size_t n);

    class FrameDecoder {
    public:
        bool Feed(const uint8_t* data, size_t n, std::vector<Frame>& out);

    private:
        std::vector<uint8_t> buffer_;
        bool failed_ = false;
    };
}
