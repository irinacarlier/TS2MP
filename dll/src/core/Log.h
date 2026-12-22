#pragma once
#include <filesystem>

namespace ts2mp::log {
    void Open(const std::filesystem::path& dir);
    void Write(const char* fmt, ...);
    void Close();
}
