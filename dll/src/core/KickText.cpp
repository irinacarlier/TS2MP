#include "core/KickText.h"

namespace ts2mp {
    std::string KickMessage(std::string_view reason, std::string_view hostText, const std::function<std::string(std::string_view)>& text)
    {
        std::string key = "kick." + std::string(reason);
        std::string message = text(key);
        bool known = !reason.empty() && message != key;
        if (!known) message = text("kick.unknown");
        bool showHost = !known || reason == "admin" || reason == "banned";
        if (showHost && !hostText.empty()) message += " " + std::string(hostText);
        return message;
    }
}
