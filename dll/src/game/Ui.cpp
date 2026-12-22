#include "game/Ui.h"
#include "core/Lang.h"
#include "core/Log.h"
#include "game/GameThread.h"
#include "game/Gzcom.h"
#include "game/Patch.h"
#include "game/RZString.h"
#include <mutex>
#include <optional>
#include <vector>
#include <windows.h>

namespace ts2mp::ui {
    namespace {
        // cTSWinPictureDialog: GZCOM GetClassObject(0x2797D85A, 0x2797D85A); cIGZWinMsgBox interface (vtable 0xA0DD9A08):
        // +0x0C window (object - 0xF8), +0x14 AddButton(cIGZString*, id), +0x24 SetCallback(fn, ctx): only called for text-field
        // boxes (0xA05C5D8A: stored at object+0x120/+0x124), +0x28 SetText(cIGZString*), +0x44 SetTitle(cIGZString*).
        // 0xA020DE51()->vt+0x144(window) runs the box modally and returns once a button closed it (observed: OK arrives
        // as message 3 / 0x287259F6 with the button id 0x5301814A).
        constexpr uint32_t kPictureDialog = 0x2797D85A;
        constexpr uint32_t kMsgBoxVtable = 0xA0DD9A08;
        constexpr uint32_t kOkButton = 0x5301814A;

        std::wstring Wide(const std::string& utf8)
        {
            int n = MultiByteToWideChar(CP_UTF8, 0, utf8.c_str(), -1, nullptr, 0);
            std::wstring out(n > 0 ? n - 1 : 0, L'\0');
            if (n > 1) MultiByteToWideChar(CP_UTF8, 0, utf8.c_str(), -1, out.data(), n);
            return out;
        }

        cIGZCOM* g_com = nullptr;
        cIGZFrameWork* g_framework = nullptr;
        std::mutex g_mutex;
        std::optional<std::string> g_pending;
        bool g_screenReady = false;
        bool g_shown = false;

        // 0xA0C3981F (RET 4, ecx unused) posts game message 0x4BEB45BB with its argument. 0xA0C296B4 sends 0x40000 when
        // the EA launcher asks the game to shut down: the game then quits cleanly, without its confirmation box.
        // WM_CLOSE asks for confirmation; framework Quit (slot 19) crashes at shutdown in cTSAudioSoundManager
        // (vtable 0xA0DA92E0) slot 17 (0xA021B0A9, +0x98 already gone).
        constexpr uint32_t kPostAppRequest = 0xA0C3981F;
        constexpr uint32_t kQuitRequest = 0x40000;

        std::vector<patch::Check> QuitChecks() { return {{kPostAppRequest, {0xB8}}, {0xA0C398A6, {0xC9, 0xC2, 0x04, 0x00}}}; }

        void CALLBACK QuitNow(HWND, UINT, UINT_PTR timer, DWORD)
        {
            KillTimer(nullptr, timer);
            if (patch::Verify(QuitChecks())) {
                log::Write("ui: asking the game to quit");
                reinterpret_cast<void(__fastcall*)(void*, void*, uint32_t)>(patch::Rebase(kPostAppRequest))(nullptr, nullptr, kQuitRequest);
            } else {
                log::Write("ui: quit request code differs, quitting through the framework");
                if (g_framework) g_framework->Quit(0);
                else PostQuitMessage(0);
            }
        }

        // The box is still closing when it returns: the quit request waits for a later top-level tick.
        void OnBoxClosed()
        {
            log::Write("ui: message box closed");
            SetTimer(nullptr, 0, 200, &QuitNow);
        }

        void* FindMsgBox(void* object)
        {
            if (!object) return nullptr;
            if (*static_cast<uintptr_t*>(object) == patch::Rebase(kMsgBoxVtable)) return object;
            void* inner = static_cast<char*>(object) + 0xF8;
            if (*static_cast<uintptr_t*>(inner) == patch::Rebase(kMsgBoxVtable)) return inner;
            log::Write("ui: picture dialog vtable 0x%08X unexpected",
                       static_cast<uint32_t>(*static_cast<uintptr_t*>(object) - patch::Rebase(0xA0000000) + 0xA0000000));
            return nullptr;
        }

        bool ShowNow(const std::string& text)
        {
            void* object = nullptr;
            if (!g_com || !g_com->GetClassObject(kPictureDialog, kPictureDialog, &object) || !object) {
                log::Write("ui: picture dialog unavailable");
                return false;
            }
            void* box = FindMsgBox(object);
            void* alerts = reinterpret_cast<void*(__fastcall*)(void*)>(patch::Rebase(0xA020DE51))(nullptr);
            if (!box || !alerts) return false;
            static RZString title(lang::Text("box.title"));
            static RZString ok(lang::Text("box.ok"));
            static std::optional<RZString> body;
            body.emplace(text + " " + lang::Text("box.closing"));
            VCall<void>(box, 0x44, static_cast<void*>(&title));
            VCall<void>(box, 0x28, static_cast<void*>(&*body));
            VCall<void>(box, 0x14, static_cast<void*>(&ok), kOkButton);
            void* window = VCall<void*>(box, 0x0C);
            log::Write("ui: message box shown");
            VCall<void>(alerts, 0x144, window);
            OnBoxClosed();
            return true;
        }

        void ShowPending()
        {
            std::optional<std::string> text;
            {
                std::lock_guard<std::mutex> lock(g_mutex);
                if (!g_screenReady || g_shown || !g_pending) return;
                g_shown = true;
                text = g_pending;
            }
            if (!ShowNow(*text)) {
                log::Write("ui: falling back to a Windows message box");
                MessageBoxW(nullptr, Wide(*text + " " + lang::Text("box.closing")).c_str(),
                            Wide(lang::Text("box.title")).c_str(), MB_OK | MB_ICONWARNING);
                OnBoxClosed();
            }
        }
    }

    bool Init(cIGZCOM* com, cIGZFrameWork* framework)
    {
        g_com = com;
        g_framework = framework;
        return com != nullptr;
    }

    void QueueClosingMessage(std::string text)
    {
        {
            std::lock_guard<std::mutex> lock(g_mutex);
            if (g_pending) return;
            g_pending = std::move(text);
        }
        game_thread::Post(ShowPending);
    }

    void OnScreenReady()
    {
        {
            std::lock_guard<std::mutex> lock(g_mutex);
            if (g_screenReady) return;
            g_screenReady = true;
        }
        log::Write("ui: first screen ready");
        game_thread::Post(ShowPending);
    }

    void FatalWindowsMessage(const std::string& utf8)
    {
        MessageBoxW(nullptr, Wide(utf8 + " " + lang::Text("box.closing")).c_str(), Wide(lang::Text("box.title")).c_str(),
                    MB_OK | MB_ICONWARNING);
        log::Write("ui: fatal message closed, exiting");
        log::Close();
        ExitProcess(0);
    }
}
