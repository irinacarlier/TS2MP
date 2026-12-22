#pragma once
#include <string>

namespace ts2mp::loading_bar {
    bool Install();
    // Game thread. While on, the line under the startup loading animation shows this text instead of the game's tips.
    void ShowText(const std::string& utf8);
    void Stop();
}
