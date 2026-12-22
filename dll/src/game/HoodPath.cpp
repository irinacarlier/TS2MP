#include "game/HoodPath.h"
#include "core/HoodMap.h"
#include "core/Log.h"
#include "game/StartupGate.h"
#include <atomic>
#include <cstring>
#include <memory>
#include <shlobj.h>
#include <string>
#include <windows.h>

namespace ts2mp::hood_path {
    namespace {
        // Read by every thread that opens a file; a replaced map is never freed (a reader may still hold it).
        std::atomic<HoodMap*> g_map{nullptr};
        std::wstring g_documents;
        std::atomic<int> g_logged{0};

        std::wstring Widen(const char* s)
        {
            int n = MultiByteToWideChar(CP_ACP, 0, s, -1, nullptr, 0);
            std::wstring out(n > 0 ? n - 1 : 0, L'\0');
            if (n > 1) MultiByteToWideChar(CP_ACP, 0, s, -1, out.data(), n);
            return out;
        }

        void Trace(const char* op, const std::wstring& to)
        {
            if (g_logged.fetch_add(1) < 20)
                log::Write("hood_path: %s state %d -> %ls", op, startup_gate::CurrentState(), to.c_str());
        }

        struct WideArg {
            std::wstring mapped;
            bool ok = false;
            WideArg(const char* op, const wchar_t* in)
            {
                HoodMap* map = g_map.load();
                if (!in || !map) return;
                auto m = map->Map(in);
                if (!m) return;
                mapped = std::move(*m);
                ok = true;
                Trace(op, mapped);
            }
            const wchar_t* Or(const wchar_t* original) const { return ok ? mapped.c_str() : original; }
        };

        // A redirected path the ANSI code page cannot hold exactly is replaced by an invalid name, so the call fails
        // instead of reaching the real folder or a best-fit look-alike.
        struct AnsiArg {
            std::string mapped;
            bool ok = false;
            AnsiArg(const char* op, const char* in)
            {
                HoodMap* map = g_map.load();
                if (!in || !map) return;
                auto m = map->Map(Widen(in));
                if (!m) return;
                ok = true;
                auto ansi = ToAnsiExact(*m, CP_ACP);
                if (!ansi) {
                    mapped = "|";
                    log::Write("hood_path: %s target not representable in the ANSI code page, call refused", op);
                    return;
                }
                mapped = std::move(*ansi);
                Trace(op, *m);
            }
            const char* Or(const char* original) const { return ok ? mapped.c_str() : original; }
        };

#define TS2MP_ORIGINAL(name) decltype(&name) o_##name = nullptr
        TS2MP_ORIGINAL(CreateFileW); TS2MP_ORIGINAL(CreateFileA);
        TS2MP_ORIGINAL(FindFirstFileW); TS2MP_ORIGINAL(FindFirstFileA);
        TS2MP_ORIGINAL(FindFirstFileExW); TS2MP_ORIGINAL(FindFirstFileExA);
        TS2MP_ORIGINAL(GetFileAttributesW); TS2MP_ORIGINAL(GetFileAttributesA);
        TS2MP_ORIGINAL(GetFileAttributesExW); TS2MP_ORIGINAL(GetFileAttributesExA);
        TS2MP_ORIGINAL(CreateDirectoryW); TS2MP_ORIGINAL(CreateDirectoryA);
        TS2MP_ORIGINAL(DeleteFileW); TS2MP_ORIGINAL(DeleteFileA);
        TS2MP_ORIGINAL(RemoveDirectoryW); TS2MP_ORIGINAL(RemoveDirectoryA);
        TS2MP_ORIGINAL(MoveFileExW); TS2MP_ORIGINAL(MoveFileWithProgressW);
        TS2MP_ORIGINAL(CopyFileW); TS2MP_ORIGINAL(CopyFileExW);

        HANDLE WINAPI H_CreateFileW(LPCWSTR p, DWORD a, DWORD s, LPSECURITY_ATTRIBUTES sa, DWORD c, DWORD f, HANDLE t)
        { WideArg m("open", p); return o_CreateFileW(m.Or(p), a, s, sa, c, f, t); }
        HANDLE WINAPI H_CreateFileA(LPCSTR p, DWORD a, DWORD s, LPSECURITY_ATTRIBUTES sa, DWORD c, DWORD f, HANDLE t)
        { AnsiArg m("open", p); return o_CreateFileA(m.Or(p), a, s, sa, c, f, t); }
        HANDLE WINAPI H_FindFirstFileW(LPCWSTR p, LPWIN32_FIND_DATAW d)
        { WideArg m("list", p); return o_FindFirstFileW(m.Or(p), d); }
        HANDLE WINAPI H_FindFirstFileA(LPCSTR p, LPWIN32_FIND_DATAA d)
        { AnsiArg m("list", p); return o_FindFirstFileA(m.Or(p), d); }
        HANDLE WINAPI H_FindFirstFileExW(LPCWSTR p, FINDEX_INFO_LEVELS l, LPVOID d, FINDEX_SEARCH_OPS o, LPVOID f, DWORD x)
        { WideArg m("list", p); return o_FindFirstFileExW(m.Or(p), l, d, o, f, x); }
        HANDLE WINAPI H_FindFirstFileExA(LPCSTR p, FINDEX_INFO_LEVELS l, LPVOID d, FINDEX_SEARCH_OPS o, LPVOID f, DWORD x)
        { AnsiArg m("list", p); return o_FindFirstFileExA(m.Or(p), l, d, o, f, x); }
        DWORD WINAPI H_GetFileAttributesW(LPCWSTR p)
        { WideArg m("attributes", p); return o_GetFileAttributesW(m.Or(p)); }
        DWORD WINAPI H_GetFileAttributesA(LPCSTR p)
        { AnsiArg m("attributes", p); return o_GetFileAttributesA(m.Or(p)); }
        BOOL WINAPI H_GetFileAttributesExW(LPCWSTR p, GET_FILEEX_INFO_LEVELS l, LPVOID d)
        { WideArg m("attributes", p); return o_GetFileAttributesExW(m.Or(p), l, d); }
        BOOL WINAPI H_GetFileAttributesExA(LPCSTR p, GET_FILEEX_INFO_LEVELS l, LPVOID d)
        { AnsiArg m("attributes", p); return o_GetFileAttributesExA(m.Or(p), l, d); }
        BOOL WINAPI H_CreateDirectoryW(LPCWSTR p, LPSECURITY_ATTRIBUTES sa)
        { WideArg m("mkdir", p); return o_CreateDirectoryW(m.Or(p), sa); }
        BOOL WINAPI H_CreateDirectoryA(LPCSTR p, LPSECURITY_ATTRIBUTES sa)
        { AnsiArg m("mkdir", p); return o_CreateDirectoryA(m.Or(p), sa); }
        BOOL WINAPI H_DeleteFileW(LPCWSTR p)
        { WideArg m("delete", p); return o_DeleteFileW(m.Or(p)); }
        BOOL WINAPI H_DeleteFileA(LPCSTR p)
        { AnsiArg m("delete", p); return o_DeleteFileA(m.Or(p)); }
        BOOL WINAPI H_RemoveDirectoryW(LPCWSTR p)
        { WideArg m("rmdir", p); return o_RemoveDirectoryW(m.Or(p)); }
        BOOL WINAPI H_RemoveDirectoryA(LPCSTR p)
        { AnsiArg m("rmdir", p); return o_RemoveDirectoryA(m.Or(p)); }
        BOOL WINAPI H_MoveFileExW(LPCWSTR a, LPCWSTR b, DWORD f)
        { WideArg x("move", a), y("move to", b); return o_MoveFileExW(x.Or(a), y.Or(b), f); }
        BOOL WINAPI H_MoveFileWithProgressW(LPCWSTR a, LPCWSTR b, LPPROGRESS_ROUTINE r, LPVOID d, DWORD f)
        { WideArg x("move", a), y("move to", b); return o_MoveFileWithProgressW(x.Or(a), y.Or(b), r, d, f); }
        BOOL WINAPI H_CopyFileW(LPCWSTR a, LPCWSTR b, BOOL f)
        { WideArg x("copy", a), y("copy to", b); return o_CopyFileW(x.Or(a), y.Or(b), f); }
        BOOL WINAPI H_CopyFileExW(LPCWSTR a, LPCWSTR b, LPPROGRESS_ROUTINE r, LPVOID d, LPBOOL c, DWORD f)
        { WideArg x("copy", a), y("copy to", b); return o_CopyFileExW(x.Or(a), y.Or(b), r, d, c, f); }

        struct Hook {
            const char* name;
            void** original;
            void* replacement;
            uint8_t* entry;
            bool optional;
        };
#define TS2MP_HOOK(name) Hook{#name, reinterpret_cast<void**>(&o_##name), reinterpret_cast<void*>(&H_##name), nullptr, false}
// Higher-level copies and moves: KernelBase routes CopyFileW and MoveFileExW through internal code, not these exports.
#define TS2MP_OPTIONAL_HOOK(name) Hook{#name, reinterpret_cast<void**>(&o_##name), reinterpret_cast<void*>(&H_##name), nullptr, true}
        Hook g_hooks[] = {
            TS2MP_HOOK(CreateFileW), TS2MP_HOOK(CreateFileA), TS2MP_HOOK(FindFirstFileW), TS2MP_HOOK(FindFirstFileA),
            TS2MP_HOOK(FindFirstFileExW), TS2MP_HOOK(FindFirstFileExA), TS2MP_HOOK(GetFileAttributesW),
            TS2MP_HOOK(GetFileAttributesA), TS2MP_HOOK(GetFileAttributesExW), TS2MP_HOOK(GetFileAttributesExA),
            TS2MP_HOOK(CreateDirectoryW), TS2MP_HOOK(CreateDirectoryA), TS2MP_HOOK(DeleteFileW), TS2MP_HOOK(DeleteFileA),
            TS2MP_HOOK(RemoveDirectoryW), TS2MP_HOOK(RemoveDirectoryA), TS2MP_HOOK(MoveFileExW),
            TS2MP_OPTIONAL_HOOK(MoveFileWithProgressW), TS2MP_HOOK(CopyFileW), TS2MP_OPTIONAL_HOOK(CopyFileExW),
        };

        // KernelBase exports (Windows 11, x86) start with mov edi,edi; push ebp; mov ebp,esp. Those 5 bytes move to a
        // trampoline followed by JMP entry+5, and the entry becomes JMP replacement.
        constexpr uint8_t kPrologue[5] = {0x8B, 0xFF, 0x55, 0x8B, 0xEC};

        bool Detour(Hook& h)
        {
            uint8_t* tramp = static_cast<uint8_t*>(VirtualAlloc(nullptr, 16, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE));
            if (!tramp) return false;
            memcpy(tramp, h.entry, 5);
            tramp[5] = 0xE9;
            *reinterpret_cast<int32_t*>(tramp + 6) = static_cast<int32_t>(reinterpret_cast<uintptr_t>(h.entry + 5) - reinterpret_cast<uintptr_t>(tramp + 10));
            *h.original = tramp;
            uint8_t jump[5] = {0xE9};
            *reinterpret_cast<int32_t*>(jump + 1) = static_cast<int32_t>(reinterpret_cast<uintptr_t>(h.replacement) - reinterpret_cast<uintptr_t>(h.entry + 5));
            DWORD old = 0;
            if (!VirtualProtect(h.entry, 5, PAGE_EXECUTE_READWRITE, &old)) return false;
            memcpy(h.entry, jump, 5);
            VirtualProtect(h.entry, 5, old, &old);
            FlushInstructionCache(GetCurrentProcess(), h.entry, 5);
            return true;
        }
    }

    bool Install(const std::filesystem::path& neighborhoodsDir)
    {
        wchar_t documents[MAX_PATH];
        if (FAILED(SHGetFolderPathW(nullptr, CSIDL_PERSONAL, nullptr, 0, documents))) {
            log::Write("hood_path: Documents folder not found");
            return false;
        }
        HMODULE kernelBase = GetModuleHandleW(L"kernelbase.dll");
        for (Hook& h : g_hooks) {
            h.entry = kernelBase ? reinterpret_cast<uint8_t*>(GetProcAddress(kernelBase, h.name)) : nullptr;
            if (h.entry && memcmp(h.entry, kPrologue, sizeof kPrologue) == 0) continue;
            if (h.entry)
                log::Write("hood_path: %s starts with %02X %02X %02X %02X %02X", h.name, h.entry[0], h.entry[1], h.entry[2], h.entry[3], h.entry[4]);
            if (!h.optional) {
                log::Write("hood_path: %s cannot be hooked, nothing hooked", h.name);
                return false;
            }
            h.entry = nullptr;
        }
        std::error_code ec;
        std::filesystem::create_directories(neighborhoodsDir, ec);
        if (!ToAnsiExact(neighborhoodsDir.wstring(), CP_ACP))
            log::Write("hood_path: target not representable in the ANSI code page, ANSI file calls there will fail");
        g_documents = documents;
        g_map = new HoodMap(documents, neighborhoodsDir.wstring());
        for (Hook& h : g_hooks)
            if (h.entry && !Detour(h)) {
                log::Write("hood_path: %s could not be hooked", h.name);
                return false;
            }
        log::Write("hood_path: %ls\\EA Games\\*\\Neighborhoods -> %ls", documents, neighborhoodsDir.c_str());
        return true;
    }

    void Retarget(const std::filesystem::path& neighborhoodsDir)
    {
        if (!g_map.load()) return;
        std::error_code ec;
        std::filesystem::create_directories(neighborhoodsDir, ec);
        g_map = new HoodMap(g_documents, neighborhoodsDir.wstring());
        log::Write("hood_path: now -> %ls", neighborhoodsDir.c_str());
    }
}
