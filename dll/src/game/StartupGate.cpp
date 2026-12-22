#include "game/StartupGate.h"
#include "core/Log.h"
#include <atomic>
#include <windows.h>

namespace ts2mp::startup_gate {
    namespace {
        std::atomic<int> g_currentState{-1};
        // 0xA0C3D316 calls the init step 0xA0C3FD0A (thiscall, 1 stack arg, RET 4) at 0xA0C3D366, once per tick.
        // State at this+0x10. Observed 2026-12-21: 0 -> 2 -> 5 -> 4 -> 6 (window shown from 2, loading screen
        // ticks in 6) -> 8 (neighborhood folders) -> 9 -> 3 -> 10..28; manager slot 3 loads the list at state 26.
        // Every tick returned 1; returning 1 without running the step re-runs the same state on the next tick.
        // Nothing under Neighborhoods is touched before state 8. While held, the game pumps no window messages:
        // without PumpWindowMessages Windows marks the window as not responding.
        constexpr uint32_t kCallSite = 0xA0C3D366;
        constexpr uint32_t kStep = 0xA0C3FD0A;
        constexpr int kNeighborhoodState = 8;

        using StepFn = char(__fastcall*)(void* self, void* edx, uint32_t arg);
        StepFn g_original = nullptr;
        std::function<bool()> g_mayContinue;
        bool g_released = false;
        bool g_holding = false;

        void PumpWindowMessages()
        {
            MSG msg;
            while (PeekMessageW(&msg, nullptr, 0, 0, PM_REMOVE)) {
                if (msg.message == WM_QUIT) {
                    PostQuitMessage(static_cast<int>(msg.wParam));
                    return;
                }
                bool input = (msg.message >= WM_KEYFIRST && msg.message <= WM_KEYLAST) ||
                             (msg.message >= WM_MOUSEFIRST && msg.message <= WM_MOUSELAST);
                if (input) continue;
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        char __fastcall Step(void* self, void* edx, uint32_t arg)
        {
            int state = *reinterpret_cast<int*>(reinterpret_cast<char*>(self) + 0x10);
            g_currentState = state;
            if (state == kNeighborhoodState && !g_released) {
                if (g_mayContinue && !g_mayContinue()) {
                    if (!g_holding) log::Write("startup_gate: holding before neighborhood registration");
                    g_holding = true;
                    PumpWindowMessages();
                    Sleep(10);
                    return 1;
                }
                g_released = true;
                log::Write("startup_gate: released");
            }
            return g_original(self, edx, arg);
        }
    }

    std::vector<patch::Check> Checks()
    {
        return {{kCallSite, {0xE8, 0x9F, 0x29, 0x00, 0x00}}, {kStep, {0x55, 0x83, 0xEC, 0x60}}};
    }

    int CurrentState() { return g_currentState; }

    bool Install(std::function<bool()> mayContinue)
    {
        g_mayContinue = std::move(mayContinue);
        return patch::RedirectCall(kCallSite, reinterpret_cast<const void*>(&Step), reinterpret_cast<void**>(&g_original));
    }
}
