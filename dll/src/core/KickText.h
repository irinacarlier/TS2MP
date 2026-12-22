#pragma once
#include <functional>
#include <string>
#include <string_view>

namespace ts2mp {
    // text(key) returns the key itself when the language has no such text.
    std::string KickMessage(std::string_view reason, std::string_view hostText, const std::function<std::string(std::string_view)>& text);
}
