#include <os/log.h>

void sharecraft_log(unsigned char level, const char *line) {
    // Only called by the single diagnostics worker.
    static os_log_t log;
    if (!log) log = os_log_create("com.sharecraft.desktop", "diagnostics");
    switch (level) {
        case 1: os_log_error(log, "%{public}s", line); break;
        case 2: os_log(log, "%{public}s", line); break;
        case 3: os_log_info(log, "%{public}s", line); break;
        default: os_log_debug(log, "%{public}s", line); break;
    }
}
