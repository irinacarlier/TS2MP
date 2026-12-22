#pragma once
#include <optional>
#include <string>
#include <string_view>

namespace ts2mp {
    // Maps <documents>\EA Games\<game>\Neighborhoods[\rest] to <target>[\rest]; any other path is left alone.
    class HoodMap {
    public:
        HoodMap(std::wstring_view documents, std::wstring_view target);
        std::optional<std::wstring> Map(std::wstring_view path) const;

    private:
        std::wstring documents_;
        std::wstring target_;
    };

    // The path in the given ANSI code page, or nothing if any character would be replaced or best-fitted.
    std::optional<std::string> ToAnsiExact(std::wstring_view path, unsigned codePage);
}
