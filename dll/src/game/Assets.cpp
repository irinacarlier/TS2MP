#include "game/Assets.h"
#include "core/Log.h"
#include "core/Paths.h"
#include "game/Patch.h"
#include "game/RZString.h"
#include <cstdint>
#include <filesystem>
#include <fstream>
#include <string>
#include <vector>

namespace ts2mp::assets {
    namespace {
        // Neighborhood menu (UI 0x49001017): window 0xABC (clsid 0x4D9CCDB1) animates the plumbob over the logo from the strip
        // IMG {0x856DDBAC, 0x499DB772, 0xCCC30200}, 31 frames of 85x84 (Base ui.package). The embedded package holds the TS2MP
        // strip (green and orange plumbobs) under the same key; observed 2026-12-22 to win over the game's copy.
        // cTSPersistSystem = 0xA0B390C0(); vt+0x54(class 0x656B8F0C, out**, 1, directory, name without ".package", 1, 1)
        // opens a package (RE-02).
        constexpr uint32_t kPackageClass = 0x656B8F0C;
        constexpr const wchar_t* kName = L"TS2MP";

        bool WriteIfChanged(const std::filesystem::path& file, const void* data, size_t size)
        {
            std::error_code ec;
            if (std::filesystem::file_size(file, ec) == size && !ec) {
                std::ifstream in(file, std::ios::binary);
                std::vector<char> current(size);
                if (in.read(current.data(), static_cast<std::streamsize>(size)) && memcmp(current.data(), data, size) == 0) return true;
            }
            std::filesystem::create_directories(file.parent_path(), ec);
            std::filesystem::path part = file;
            part += L".part";
            {
                std::ofstream out(part, std::ios::binary | std::ios::trunc);
                if (!out.write(static_cast<const char*>(data), static_cast<std::streamsize>(size))) return false;
            }
            return MoveFileExW(part.c_str(), file.c_str(), MOVEFILE_REPLACE_EXISTING) != 0;
        }

        std::string Ansi(const std::wstring& wide)
        {
            BOOL lossy = FALSE;
            int n = WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, wide.c_str(), -1, nullptr, 0, nullptr, &lossy);
            if (n <= 0 || lossy) return {};
            std::string out(n - 1, '\0');
            WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, wide.c_str(), -1, out.data(), n, nullptr, nullptr);
            return out;
        }
    }

    bool OpenLogoPackage(HMODULE self)
    {
        HRSRC info = FindResourceW(self, L"LOGO_PACKAGE", MAKEINTRESOURCEW(10));
        HGLOBAL handle = info ? LoadResource(self, info) : nullptr;
        const void* data = handle ? LockResource(handle) : nullptr;
        if (!data) { log::Write("assets: logo package resource missing"); return false; }
        std::filesystem::path dir = paths::AppData() / L"assets";
        if (!WriteIfChanged(dir / (std::wstring(kName) + L".package"), data, SizeofResource(self, info))) {
            log::Write("assets: could not write the logo package");
            return false;
        }
        std::string dirA = Ansi(dir.wstring() + L"\\"), nameA = Ansi(kName);
        if (dirA.empty()) { log::Write("assets: AppData path not representable in the ANSI code page"); return false; }
        void* persist = reinterpret_cast<void*(__cdecl*)()>(patch::Rebase(0xA0B390C0))();
        if (!persist) return false;
        void* package = nullptr;
        using OpenFn = uint8_t(__fastcall*)(void*, void*, uint32_t, void**, uint32_t, const char*, const char*, uint32_t, uint32_t);
        uint8_t ok = reinterpret_cast<OpenFn>((*static_cast<uintptr_t**>(persist))[0x54 / 4])(persist, nullptr, kPackageClass, &package, 1,
                                                                                            dirA.c_str(), nameA.c_str(), 1, 1);
        if (package) VCall<uint32_t>(package, 0x08);
        log::Write("assets: logo package %s", ok && package ? "opened" : "not opened");
        return ok && package;
    }
}
