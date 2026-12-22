#include "game/GameThread.h"
#include "core/Log.h"
#include <deque>
#include <mutex>
#include <windows.h>

namespace ts2mp::game_thread {
    namespace {
        constexpr UINT kRunMessage = WM_APP + 1;
        std::mutex g_mutex;
        std::deque<std::function<void()>> g_tasks;
        HWND g_window = nullptr;

        void Drain()
        {
            for (;;) {
                std::function<void()> task;
                {
                    std::lock_guard<std::mutex> lock(g_mutex);
                    if (g_tasks.empty()) return;
                    task = std::move(g_tasks.front());
                    g_tasks.pop_front();
                }
                task();
            }
        }

        LRESULT CALLBACK WindowProc(HWND window, UINT message, WPARAM wParam, LPARAM lParam)
        {
            if (message == kRunMessage) {
                Drain();
                return 0;
            }
            return DefWindowProcW(window, message, wParam, lParam);
        }
    }

    bool Init()
    {
        WNDCLASSEXW wc{sizeof wc};
        wc.lpfnWndProc = WindowProc;
        wc.hInstance = GetModuleHandleW(nullptr);
        wc.lpszClassName = L"TS2MP.GameThread";
        RegisterClassExW(&wc);
        g_window = CreateWindowExW(0, wc.lpszClassName, L"", 0, 0, 0, 0, 0, HWND_MESSAGE, nullptr, wc.hInstance, nullptr);
        log::Write("game_thread: message window %p on thread %lu", static_cast<void*>(g_window), GetCurrentThreadId());
        return g_window != nullptr;
    }

    void Post(std::function<void()> task)
    {
        {
            std::lock_guard<std::mutex> lock(g_mutex);
            g_tasks.push_back(std::move(task));
        }
        if (g_window) PostMessageW(g_window, kRunMessage, 0, 0);
    }
}
