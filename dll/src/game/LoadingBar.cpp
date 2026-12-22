#include "game/LoadingBar.h"
#include "core/Log.h"
#include "game/Patch.h"
#include "game/RZString.h"
#include <cstdint>
#include <memory>

namespace ts2mp::loading_bar {
    namespace {
        // Startup loading screen, observed 2026-12-22: background cGZWinBMP 1300x980, cTSWinReiaPlayer 800x600 (the grid,
        // logo and moving yellow strip are this looping animation: there is no progress bar), cGZWinFlatRect 800x35 and,
        // at state 8, one cGZWinText 450x22 under the animation: the tip line, which the game rewrites every few seconds
        // and centres itself after each new caption.
        // cGZWinText (vtable 0xA0E55CF4): vt+0x168 SetCaption(cIGZString*) (0xA094A4A0) copies into its cRZString at
        // +0x60, relays out and redraws; vt+0xC4 width, vt+0xC8 height, vt+0x148(1) visible. Its cIGZWinText at +0xF8
        // (vtable 0xA0E55FAC) +0x20/+0x24/+0x28 set the text colour, not the text.
        constexpr uint32_t kWinText = 0xA0E55CF4;
        constexpr int kSetCaptionSlot = 0x168 / 4;
        constexpr uint32_t kSetCaption = 0xA094A4A0;

        std::unique_ptr<RZString> g_text;
        bool g_logged = false;
        // The tip line last seen, held with AddRef (cIGZUnknown slot 1, Release slot 2) so ShowText can set it at once.
        void* g_tip = nullptr;
        bool g_stopped = false;

        void Hold(void* win)
        {
            if (win == g_tip) return;
            if (win) VCall<uint32_t>(win, 0x04);
            if (g_tip) VCall<uint32_t>(g_tip, 0x08);
            g_tip = win;
        }

        void __cdecl BeforeSetCaption(void* win, const uint32_t* args)
        {
            if (g_stopped) return;
            int w = VCall<int>(win, 0xC4), h = VCall<int>(win, 0xC8);
            if (w < 100 || h > 40 || !VCall<bool>(win, 0x148, 1u)) return;
            Hold(win);
            if (!g_text) return;
            const_cast<uint32_t*>(args)[0] = reinterpret_cast<uint32_t>(g_text.get());
            if (!g_logged) { log::Write("loading_bar: tip line replaced"); g_logged = true; }
        }
    }

    bool Install()
    {
        return patch::HookBefore(kWinText, kSetCaptionSlot, kSetCaption, &BeforeSetCaption);
    }

    void ShowText(const std::string& utf8)
    {
        g_text = std::make_unique<RZString>(utf8);
        if (g_tip) VCall<void>(g_tip, 0x168, g_text.get());
    }

    void Stop()
    {
        g_stopped = true;
        g_text.reset();
        Hold(nullptr);
    }
}
