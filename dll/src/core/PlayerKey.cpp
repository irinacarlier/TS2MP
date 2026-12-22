#include "core/PlayerKey.h"
#include "core/Hex.h"
#include "core/Log.h"
#include <string>
#include <windows.h>
#include <bcrypt.h>

namespace ts2mp {
    namespace {
        enum class ReadStatus { Missing, Unreadable, Invalid, Ok };

        ReadStatus Read(const std::filesystem::path& file, ed25519::Seed& seed)
        {
            HANDLE h = CreateFileW(file.c_str(), GENERIC_READ, FILE_SHARE_READ, nullptr, OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, nullptr);
            if (h == INVALID_HANDLE_VALUE) {
                DWORD error = GetLastError();
                return error == ERROR_FILE_NOT_FOUND || error == ERROR_PATH_NOT_FOUND ? ReadStatus::Missing : ReadStatus::Unreadable;
            }
            char buffer[256];
            DWORD got = 0;
            BOOL ok = ReadFile(h, buffer, sizeof buffer, &got, nullptr);
            CloseHandle(h);
            if (!ok) return ReadStatus::Unreadable;
            std::string_view text(buffer, got);
            if (text.substr(0, 3) == "\xEF\xBB\xBF") text.remove_prefix(3);
            size_t begin = text.find_first_not_of(" \t\r\n"), end = text.find_last_not_of(" \t\r\n");
            ReadStatus status = ReadStatus::Invalid;
            if (begin != std::string_view::npos) {
                auto bytes = FromHex(text.substr(begin, end - begin + 1));
                if (bytes && bytes->size() == seed.size()) {
                    std::copy(bytes->begin(), bytes->end(), seed.begin());
                    status = ReadStatus::Ok;
                }
                if (bytes) SecureZeroMemory(bytes->data(), bytes->size());
            }
            SecureZeroMemory(buffer, sizeof buffer);
            return status;
        }

        // Writes a unique temporary file, then renames it without replacing: if another game instance created the key
        // first, its key wins and is read back.
        bool Publish(const std::filesystem::path& file, const ed25519::Seed& seed)
        {
            std::filesystem::path tmp = file;
            tmp += L"." + std::to_wstring(GetCurrentProcessId()) + L".tmp";
            HANDLE h = CreateFileW(tmp.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, nullptr);
            if (h == INVALID_HANDLE_VALUE) return false;
            std::string line = ToHex(seed.data(), seed.size()) + "\n";
            DWORD written = 0;
            bool ok = WriteFile(h, line.data(), static_cast<DWORD>(line.size()), &written, nullptr) && written == line.size() &&
                      FlushFileBuffers(h);
            SecureZeroMemory(line.data(), line.size());
            CloseHandle(h);
            if (ok) ok = MoveFileExW(tmp.c_str(), file.c_str(), MOVEFILE_WRITE_THROUGH) != 0;
            if (!ok) DeleteFileW(tmp.c_str());
            return ok;
        }
    }

    std::optional<ed25519::Seed> LoadOrCreatePlayerKey(const std::filesystem::path& file)
    {
        ed25519::Seed seed{};
        ReadStatus status = Read(file, seed);
        if (status == ReadStatus::Ok) return seed;
        if (status == ReadStatus::Unreadable) {
            log::Write("identity: key file exists but cannot be read");
            return std::nullopt;
        }
        std::error_code ec;
        std::filesystem::create_directories(file.parent_path(), ec);
        if (status == ReadStatus::Invalid) {
            std::filesystem::path bad = file;
            bad += L".bad";
            if (!MoveFileExW(file.c_str(), bad.c_str(), MOVEFILE_REPLACE_EXISTING)) {
                log::Write("identity: invalid key file cannot be set aside");
                return std::nullopt;
            }
            log::Write("identity: invalid key file kept as identity.key.bad");
        }
        if (!BCRYPT_SUCCESS(BCryptGenRandom(nullptr, seed.data(), static_cast<ULONG>(seed.size()), BCRYPT_USE_SYSTEM_PREFERRED_RNG))) {
            log::Write("identity: random generator failed");
            return std::nullopt;
        }
        if (Publish(file, seed)) {
            log::Write("identity: new player key created");
            return seed;
        }
        if (Read(file, seed) == ReadStatus::Ok) return seed;
        log::Write("identity: cannot write the key file");
        return std::nullopt;
    }
}
