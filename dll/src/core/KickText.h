#pragma once
#include <functional>
#include <string>
#include <string_view>

namespace ts2mp {
    std::string KickMessage(std::string_view reason, std::string_view hostText, const std::function<std::string(std::string_view)>& text);
}
