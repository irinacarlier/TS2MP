#include "core/Log.h"
#include <cstdarg>
#include <cstdio>
#include <mutex>
#include <string>
#include <windows.h>

namespace ts2mp::log {
    namespace {
        constexpr int kKeptOldLogs = 4;
        std::mutex g_mutex;
        FILE* g_file = nullptr;

        std::filesystem::path OldLog(const std::filesystem::path& dir, int index)
        {
            return dir / ("dll." + std::to_string(index) + ".log");
        }

        void Rotate(const std::filesystem::path& dir)
        {
            std::error_code ec;
            std::filesystem::remove(OldLog(dir, kKeptOldLogs), ec);
            for (int i = kKeptOldLogs - 1; i >= 1; --i)
                if (std::filesystem::exists(OldLog(dir, i), ec)) std::filesystem::rename(OldLog(dir, i), OldLog(dir, i + 1), ec);
            if (std::filesystem::exists(dir / "dll.log", ec)) std::filesystem::rename(dir / "dll.log", OldLog(dir, 1), ec);
        }
    }

    void Open(const std::filesystem::path& dir)
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        if (g_file) fclose(g_file);
        g_file = nullptr;
        std::error_code ec;
        std::filesystem::create_directories(dir, ec);
        Rotate(dir);
        g_file = _wfsopen((dir / "dll.log").c_str(), L"wb", _SH_DENYWR);
    }

    void Write(const char* fmt, ...)
    {
        char message[2048];
        va_list args;
        va_start(args, fmt);
        vsnprintf(message, sizeof message, fmt, args);
        va_end(args);

        SYSTEMTIME t;
        GetLocalTime(&t);
        std::lock_guard<std::mutex> lock(g_mutex);
        if (!g_file) return;
        fprintf(g_file, "%04u-%02u-%02u %02u:%02u:%02u.%03u [%lu] %s\r\n", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute,
                t.wSecond, t.wMilliseconds, GetCurrentThreadId(), message);
        fflush(g_file);
    }

    void Close()
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        if (g_file) fclose(g_file);
        g_file = nullptr;
    }
}
