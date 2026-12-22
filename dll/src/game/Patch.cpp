#include "game/Patch.h"
#include "core/Log.h"
#include <cstring>
#include <windows.h>

namespace ts2mp::patch {
    namespace {
        constexpr uint32_t kStaticBase = 0xA0000000;

        bool Write(uintptr_t at, const void* bytes, size_t n)
        {
            DWORD old = 0;
            if (!VirtualProtect(reinterpret_cast<void*>(at), n, PAGE_EXECUTE_READWRITE, &old)) return false;
            memcpy(reinterpret_cast<void*>(at), bytes, n);
            VirtualProtect(reinterpret_cast<void*>(at), n, old, &old);
            FlushInstructionCache(GetCurrentProcess(), reinterpret_cast<void*>(at), n);
            return true;
        }
    }

    uintptr_t Rebase(uint32_t staticAddress)
    {
        return reinterpret_cast<uintptr_t>(GetModuleHandleW(nullptr)) + (staticAddress - kStaticBase);
    }

    bool Verify(const std::vector<Check>& checks)
    {
        bool ok = true;
        for (const Check& c : checks) {
            const auto* actual = reinterpret_cast<const uint8_t*>(Rebase(c.address));
            if (memcmp(actual, c.expected.data(), c.expected.size()) != 0) {
                log::Write("patch: bytes differ at 0x%08X", c.address);
                ok = false;
            }
        }
        return ok;
    }

    bool RedirectCall(uint32_t callSite, const void* target, void** original)
    {
        uintptr_t at = Rebase(callSite);
        if (*reinterpret_cast<const uint8_t*>(at) != 0xE8) return false;
        int32_t oldRel = *reinterpret_cast<const int32_t*>(at + 1);
        if (original) *original = reinterpret_cast<void*>(at + 5 + oldRel);
        int32_t rel = static_cast<int32_t>(reinterpret_cast<uintptr_t>(target) - (at + 5));
        return Write(at + 1, &rel, sizeof rel);
    }

    bool SwapVtableSlot(uint32_t vtable, int slot, const void* replacement, void** original)
    {
        uintptr_t at = Rebase(vtable) + static_cast<uintptr_t>(slot) * sizeof(void*);
        if (original) *original = *reinterpret_cast<void**>(at);
        return Write(at, &replacement, sizeof replacement);
    }

    namespace {
        struct BeforeHook {
            void* original;
            BeforeFn before;
        };
    }

    bool HookBefore(uint32_t vtable, int slot, uint32_t expectedTarget, BeforeFn before)
    {
        uintptr_t at = Rebase(vtable) + static_cast<uintptr_t>(slot) * sizeof(void*);
        if (*reinterpret_cast<uintptr_t*>(at) != Rebase(expectedTarget)) {
            log::Write("patch: vtable 0x%08X slot %d differs", vtable, slot);
            return false;
        }
        auto* hook = new BeforeHook{*reinterpret_cast<void**>(at), before};
        auto* code = static_cast<uint8_t*>(VirtualAlloc(nullptr, 40, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE));
        if (!code) return false;
        uint8_t* p = code;
        *p++ = 0x51; *p++ = 0x52; *p++ = 0x50;  // push ecx; push edx; push eax
        *p++ = 0x8D; *p++ = 0x44; *p++ = 0x24; *p++ = 0x10;  // lea eax, [esp+16] (first stack argument)
        *p++ = 0x50;                            // push eax
        *p++ = 0x51;                            // push ecx (self)
        *p++ = 0xE8;                            // call before
        *reinterpret_cast<int32_t*>(p) = static_cast<int32_t>(reinterpret_cast<uintptr_t>(before) - (reinterpret_cast<uintptr_t>(p) + 4));
        p += 4;
        *p++ = 0x83; *p++ = 0xC4; *p++ = 0x08;  // add esp, 8
        *p++ = 0x58; *p++ = 0x5A; *p++ = 0x59;  // pop eax; pop edx; pop ecx
        *p++ = 0xFF; *p++ = 0x25;               // jmp [hook->original]
        *reinterpret_cast<void***>(p) = &hook->original;
        void* thunk = code;
        return Write(at, &thunk, sizeof thunk);
    }
}
