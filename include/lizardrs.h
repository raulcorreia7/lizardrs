#ifndef LIZARDRS_H
#define LIZARDRS_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct LizardEngine LizardEngine;

typedef struct LizardBuffer {
    int32_t status;   /* 0 = ok, 1 = warnings exceeded, 2 = error */
    uint32_t warnings;
    uint8_t *ptr;
    size_t len;
    size_t cap;
} LizardBuffer;

enum LizardFormat {
    LIZARD_FORMAT_JSON = 0,
    LIZARD_FORMAT_SARIF = 1,
    LIZARD_FORMAT_CSV = 2,
    LIZARD_FORMAT_XML = 3,
    LIZARD_FORMAT_TEXT = 4,
    LIZARD_FORMAT_CHECKSTYLE = 5
};

LizardEngine *lizard_engine_new(const char *toml_config_utf8, uint32_t threads);
void lizard_engine_free(LizardEngine *engine);

LizardBuffer lizard_analyze_buffer(
    const LizardEngine *engine,
    const char *filename_utf8,
    const uint8_t *src,
    size_t src_len,
    uint32_t format_id);

LizardBuffer lizard_scan_paths(
    const LizardEngine *engine,
    const char *const *paths,
    size_t path_count,
    uint32_t format_id);

void lizard_buffer_free(LizardBuffer buf);

#ifdef __cplusplus
}
#endif

#endif /* LIZARDRS_H */
