#include "core/Identity.h"
#include "core/Sha256.h"
#include <algorithm>

namespace ts2mp {
    namespace {
        std::vector<std::wstring> Tokens(std::wstring_view line)
        {
            std::vector<std::wstring> tokens;
            std::wstring current;
            bool quoted = false, any = false;
            for (wchar_t c : line) {
                if (c == L'"') {
                    quoted = !quoted;
                    any = true;
                } else if ((c == L' ' || c == L'\t') && !quoted) {
                    if (any) tokens.push_back(current);
                    current.clear();
                    any = false;
                } else {
                    current += c;
                    any = true;
                }
            }
            if (any) tokens.push_back(current);
            return tokens;
        }

        std::filesystem::path ModulePath(HMODULE module)
        {
            std::wstring buffer(32768, L'\0');
            DWORD n = GetModuleFileNameW(module, buffer.data(), static_cast<DWORD>(buffer.size()));
            buffer.resize(n);
            return buffer;
        }
    }

    std::vector<int> ParseEpPacks(std::wstring_view commandLine)
    {
        std::vector<int> packs;
        for (const std::wstring& token : Tokens(commandLine)) {
            if (token.size() < 4 || (token[0] != L'-' && token[0] != L'/' && token[0] != L'\\')) continue;
            if (towlower(token[1]) != L'e' || towlower(token[2]) != L'p' || token[3] != L':') continue;
            packs.clear();
            size_t start = 4;
            while (start <= token.size()) {
                size_t end = token.find(L',', start);
                if (end == std::wstring::npos) end = token.size();
                std::wstring item = token.substr(start, end - start);
                if (!item.empty() && item.size() <= 2 && std::all_of(item.begin(), item.end(), iswdigit)) {
                    int n = std::stoi(item);
                    if (n >= 1 && n <= 31) packs.push_back(n);
                }
                start = end + 1;
            }
        }
        std::sort(packs.begin(), packs.end());
        packs.erase(std::unique(packs.begin(), packs.end()), packs.end());
        return packs;
    }

    std::optional<std::string> FileVersion3(const std::filesystem::path& file)
    {
        DWORD handle = 0;
        DWORD size = GetFileVersionInfoSizeW(file.c_str(), &handle);
        if (!size) return std::nullopt;
        std::vector<unsigned char> data(size);
        if (!GetFileVersionInfoW(file.c_str(), 0, size, data.data())) return std::nullopt;
        VS_FIXEDFILEINFO* info = nullptr;
        UINT length = 0;
        if (!VerQueryValueW(data.data(), L"\\", reinterpret_cast<void**>(&info), &length) || !info) return std::nullopt;
        return std::to_string(HIWORD(info->dwFileVersionMS)) + "." + std::to_string(LOWORD(info->dwFileVersionMS)) + "." +
               std::to_string(HIWORD(info->dwFileVersionLS));
    }

    std::optional<Identity> ReadIdentity(HMODULE self)
    {
        std::filesystem::path dll = ModulePath(self);
        std::optional<std::string> modVersion = FileVersion3(dll);
        std::optional<std::string> sha = Sha256File(dll);
        std::optional<std::string> gameVersion = FileVersion3(ModulePath(nullptr));
        if (!modVersion || !sha || !gameVersion) return std::nullopt;
        return Identity{*modVersion, *sha, *gameVersion, ParseEpPacks(GetCommandLineW())};
    }
}
