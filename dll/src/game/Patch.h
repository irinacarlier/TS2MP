#pragma once
#include <cstdint>
#include <vector>

namespace ts2mp::patch {
    struct Check {
        uint32_t address;
        std::vector<uint8_t> expected;
    };

    uintptr_t Rebase(uint32_t staticAddress);
    bool Verify(const std::vector<Check>& checks);
    bool RedirectCall(uint32_t callSite, const void* target, void** original);
    bool SwapVtableSlot(uint32_t vtable, int slot, const void* replacement, void** original);
    // Calls before(self, args) on entry of a thiscall vtable slot (args = first stack argument), whatever its
    // arguments, then jumps to the original.
    using BeforeFn = void(__cdecl*)(void* self, const uint32_t* args);
    bool HookBefore(uint32_t vtable, int slot, uint32_t expectedTarget, BeforeFn before);
}
