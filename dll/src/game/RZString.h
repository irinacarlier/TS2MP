#pragma once
#include "game/Patch.h"
#include <cstdint>
#include <string>

namespace ts2mp {
    // cRZString as the game builds it on the stack: vtable 0xA0D9B470, MSVC std::string at +4
    // (ctor from char* 0xA0141136, dtor 0xA0141455), refcount at +0x1C.
    struct RZString {
        uintptr_t vtable;
        uint32_t str[6];
        uint32_t refs;

        explicit RZString(const std::string& utf8) : vtable(patch::Rebase(0xA0D9B470)), str{}, refs(0)
        {
            using Ctor = void*(__fastcall*)(void* self, void* edx, const char* text);
            reinterpret_cast<Ctor>(patch::Rebase(0xA0141136))(str, nullptr, utf8.c_str());
        }
        ~RZString()
        {
            using Dtor = void(__fastcall*)(void* self, void* edx);
            vtable = patch::Rebase(0xA0D9B470);
            reinterpret_cast<Dtor>(patch::Rebase(0xA0141455))(str, nullptr);
        }
        RZString(const RZString&) = delete;
        RZString& operator=(const RZString&) = delete;
    };

    template <typename R, typename... A>
    R VCall(void* obj, int offset, A... args)
    {
        using Fn = R(__fastcall*)(void*, void*, A...);
        return reinterpret_cast<Fn>((*reinterpret_cast<uintptr_t**>(obj))[offset / 4])(obj, nullptr, args...);
    }
}
