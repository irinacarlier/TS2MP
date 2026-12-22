#include "core/Frame.h"

namespace ts2mp {
    namespace {
        void PutU32(std::vector<uint8_t>& out, uint32_t v)
        {
            for (int i = 0; i < 4; ++i) out.push_back(static_cast<uint8_t>(v >> (8 * i)));
        }

        uint32_t GetU32(const uint8_t* p)
        {
            return static_cast<uint32_t>(p[0]) | static_cast<uint32_t>(p[1]) << 8 | static_cast<uint32_t>(p[2]) << 16 |
                   static_cast<uint32_t>(p[3]) << 24;
        }

        bool ValidHeader(uint32_t length, uint8_t kind)
        {
            if (kind == kKindJson) return length >= 2 && length <= 1 + kMaxJson;
            if (kind == kKindData) return length >= 1 + 4 + 1 && length <= 1 + 4 + kMaxData;
            return false;
        }
    }

    std::vector<uint8_t> EncodeJsonFrame(std::string_view json)
    {
        std::vector<uint8_t> out;
        PutU32(out, static_cast<uint32_t>(1 + json.size()));
        out.push_back(kKindJson);
        out.insert(out.end(), json.begin(), json.end());
        return out;
    }

    std::vector<uint8_t> EncodeDataFrame(uint32_t fileId, const uint8_t* data, size_t n)
    {
        std::vector<uint8_t> out;
        PutU32(out, static_cast<uint32_t>(1 + 4 + n));
        out.push_back(kKindData);
        PutU32(out, fileId);
        out.insert(out.end(), data, data + n);
        return out;
    }

    bool FrameDecoder::Feed(const uint8_t* data, size_t n, std::vector<Frame>& out)
    {
        if (failed_) return false;
        buffer_.insert(buffer_.end(), data, data + n);
        size_t at = 0;
        while (buffer_.size() - at >= 4) {
            uint32_t length = GetU32(&buffer_[at]);
            if (length == 0) return failed_ = true, false;
            if (buffer_.size() - at < 5) break;
            uint8_t kind = buffer_[at + 4];
            if (!ValidHeader(length, kind)) return failed_ = true, false;
            if (buffer_.size() - at - 4 < length) break;
            Frame frame;
            frame.kind = kind;
            const uint8_t* body = &buffer_[at + 5];
            size_t bodySize = length - 1;
            if (kind == kKindData) {
                frame.fileId = GetU32(body);
                body += 4;
                bodySize -= 4;
            }
            frame.payload.assign(body, body + bodySize);
            out.push_back(std::move(frame));
            at += 4 + length;
        }
        buffer_.erase(buffer_.begin(), buffer_.begin() + static_cast<std::ptrdiff_t>(at));
        return true;
    }
}
