#pragma once
#include "game/Patch.h"
#include <functional>
#include <vector>

namespace ts2mp::startup_gate {
    std::vector<patch::Check> Checks();
    // mayContinue runs on the game thread at each init tick of state 8, before the neighborhood folders are
    // registered; while it returns false the tick is skipped and the loading screen keeps running.
    bool Install(std::function<bool()> mayContinue);
    int CurrentState();  // -1 before the first init tick
}
