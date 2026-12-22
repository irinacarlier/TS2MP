#include "core/PlayerKey.h"
#include "core/Hex.h"
#include "core/Log.h"
#include <fstream>
#include <iterator>
#include <string>
#include <windows.h>
#include <bcrypt.h>

namespace ts2mp {
    namespace {
        std::optional<ed25519::Seed> Read(const std::filesystem::path& file)
        {
            std::ifstream in(file, std::ios::binary);
            if (!in) return std::nullopt;
            std::string text((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
            size_t begin = text.find_first_not_of(" \t\r\n"), end = text.find_last_not_of(" \t\r\n");
            if (begin == std::string::npos) return std::nullopt;
            auto bytes = FromHex(std::string_view(text).substr(begin, end - begin + 1));
            if (!bytes || bytes->size() != 32) return std::nullopt;
            ed25519::Seed seed{};
            std::copy(bytes->begin(), bytes->end(), seed.begin());
            return seed;
        }

        bool Write(const std::filesystem::path& file, const ed25519::Seed& seed)
        {
            std::error_code ec;
            std::filesystem::create_directories(file.parent_path(), ec);
            std::filesystem::path tmp = file;
            tmp += L".tmp";
            {
                std::ofstream out(tmp, std::ios::binary | std::ios::trunc);
                if (!out) return false;
                out << ToHex(seed.data(), seed.size()) << "\n";
                if (!out.flush()) return false;
            }
            return MoveFileExW(tmp.c_str(), file.c_str(), MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH) != 0;
        }
    }

    std::optional<ed25519::Seed> LoadOrCreatePlayerKey(const std::filesystem::path& file)
    {
        if (auto seed = Read(file)) return seed;
        ed25519::Seed seed{};
        if (!BCRYPT_SUCCESS(BCryptGenRandom(nullptr, seed.data(), static_cast<ULONG>(seed.size()), BCRYPT_USE_SYSTEM_PREFERRED_RNG))) {
            log::Write("identity: random generator failed");
            return std::nullopt;
        }
        if (!Write(file, seed)) {
            log::Write("identity: cannot write the key file");
            return std::nullopt;
        }
        log::Write("identity: new player key created");
        return seed;
    }
}
