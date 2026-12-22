#pragma once
#include <initializer_list>
#include <map>
#include <optional>
#include <string>
#include <string_view>
#include <vector>
#include <windows.h>

namespace ts2mp {
    class LangTable {
    public:
        static std::optional<LangTable> Parse(std::string_view utf8);
        const std::string* Find(std::string_view key) const;
        std::vector<std::string> Keys() const;

    private:
        std::map<std::string, std::string, std::less<>> texts_;
    };

    std::string FormatText(std::string_view text, std::initializer_list<std::string_view> args);

    namespace lang {
        void Init(HMODULE self);
        std::string Text(std::string_view key, std::initializer_list<std::string_view> args = {});
    }
}
