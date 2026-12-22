#pragma once
#include <functional>

namespace ts2mp::game_thread {
    bool Init();
    void Post(std::function<void()> task);
}
