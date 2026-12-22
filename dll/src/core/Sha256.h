#pragma once
#include <cstddef>
#include <filesystem>
#include <optional>
#include <string>

namespace ts2mp {
    class Sha256 {
    public:
        Sha256();
        ~Sha256();
        Sha256(const Sha256&) = delete;
        Sha256& operator=(const Sha256&) = delete;
        void Update(const void* data, size_t n);
        std::string HexDigest();

    private:
        void* algorithm_ = nullptr;
        void* hash_ = nullptr;
    };

    std::optional<std::string> Sha256File(const std::filesystem::path& file);
}
