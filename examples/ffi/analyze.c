#include "lizardrs.h"

#include <stdio.h>
#include <string.h>

int main(void) {
    static const char source[] =
        "def classify(x):\n"
        "    if x > 0:\n"
        "        return 1\n"
        "    return 0\n";

    LizardEngine *engine = lizard_engine_new(NULL, 4);
    if (engine == NULL) {
        fprintf(stderr, "could not create lizardrs engine\n");
        return 1;
    }

    LizardBuffer report = lizard_analyze_buffer(
        engine,
        "example.py",
        (const uint8_t *)source,
        strlen(source),
        LIZARD_FORMAT_JSON);
    if (report.status == 2 || report.ptr == NULL) {
        fprintf(stderr, "analysis failed: %.*s\n", (int)report.len, (const char *)report.ptr);
        lizard_buffer_free(report);
        lizard_engine_free(engine);
        return 1;
    }

    fwrite(report.ptr, 1, report.len, stdout);
    fputc('\n', stdout);
    lizard_buffer_free(report);
    lizard_engine_free(engine);
    return 0;
}
