#include "doctest/doctest.h"
#include "core/Frame.h"
#include <string>

using namespace ts2mp;

namespace {
    std::vector<uint8_t> Header(uint32_t length, uint8_t kind)
    {
        return {static_cast<uint8_t>(length), static_cast<uint8_t>(length >> 8), static_cast<uint8_t>(length >> 16),
                static_cast<uint8_t>(length >> 24), kind};
    }

    std::string Text(const Frame& f) { return std::string(f.payload.begin(), f.payload.end()); }
}

TEST_CASE("json frame round trip")
{
    auto bytes = EncodeJsonFrame(R"({"type":"ping"})");
    FrameDecoder decoder;
    std::vector<Frame> frames;
    REQUIRE(decoder.Feed(bytes.data(), bytes.size(), frames));
    REQUIRE(frames.size() == 1);
    CHECK(frames[0].kind == kKindJson);
    CHECK(Text(frames[0]) == R"({"type":"ping"})");
}

TEST_CASE("two frames in one feed and one frame byte by byte")
{
    auto a = EncodeJsonFrame("{}");
    const uint8_t data[] = {1, 2, 3};
    auto b = EncodeDataFrame(7, data, 3);
    a.insert(a.end(), b.begin(), b.end());
    FrameDecoder decoder;
    std::vector<Frame> frames;
    REQUIRE(decoder.Feed(a.data(), a.size(), frames));
    REQUIRE(frames.size() == 2);
    CHECK(frames[1].kind == kKindData);
    CHECK(frames[1].fileId == 7);
    CHECK(frames[1].payload == std::vector<uint8_t>{1, 2, 3});

    FrameDecoder slow;
    std::vector<Frame> one;
    for (uint8_t byte : b) REQUIRE(slow.Feed(&byte, 1, one));
    CHECK(one.size() == 1);
}

TEST_CASE("invalid frames are fatal")
{
    auto expectInvalid = [](std::vector<uint8_t> bytes) {
        FrameDecoder decoder;
        std::vector<Frame> frames;
        CHECK_FALSE(decoder.Feed(bytes.data(), bytes.size(), frames));
        CHECK_FALSE(decoder.Feed(bytes.data(), 1, frames));
    };
    expectInvalid(Header(1 + static_cast<uint32_t>(kMaxJson) + 1, kKindJson));
    expectInvalid(Header(2, 3));
    expectInvalid({0, 0, 0, 0});
    expectInvalid(Header(4, kKindData));
    expectInvalid(Header(1 + 4 + static_cast<uint32_t>(kMaxData) + 1, kKindData));
}

TEST_CASE("a manifest of a few thousand files fits in one json frame")
{
    std::string json = "{\"type\":\"manifest\",\"pad\":\"" + std::string(1024 * 1024, 'x') + "\"}";
    auto bytes = EncodeJsonFrame(json);
    FrameDecoder decoder;
    std::vector<Frame> frames;
    REQUIRE(decoder.Feed(bytes.data(), bytes.size(), frames));
    REQUIRE(frames.size() == 1);
    CHECK(frames[0].payload.size() == json.size());
}
