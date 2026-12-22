#pragma once
#include <string>

class cIGZCOM;
class cIGZFrameWork;

namespace ts2mp::ui {
    bool Init(cIGZCOM* com, cIGZFrameWork* framework);
    // Any thread. Shown on the game thread once the first screen is up; OK quits the game.
    void QueueClosingMessage(std::string text);
    // Game thread, first screen up.
    void OnScreenReady();
    // Before the game window exists: Windows message box, then the process ends.
    [[noreturn]] void FatalWindowsMessage(const std::string& utf8);
}
