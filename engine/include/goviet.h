/*
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * C ABI of the GoViet Vietnamese Telex engine.
 *
 * This header is consumed by the fcitx5 addon (`src/main/cpp/goviet-im.cpp`).
 * All strings are UTF-8 and NUL terminated.  Pointers returned by the
 * `goviet_engine_*` functions are owned by the engine and stay valid until the
 * next call on the same engine.
 */
#ifndef GOVIET_H
#define GOVIET_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct GoVietEngine GoVietEngine;

/* Return values of goviet_engine_process_key(). */
#define GOVIET_RESULT_UPDATE 0
#define GOVIET_RESULT_COMMIT 1
#define GOVIET_RESULT_IGNORED 2

GoVietEngine *goviet_engine_new(void);
void goviet_engine_free(GoVietEngine *engine);

/* Drop any pending composition. */
void goviet_engine_reset(GoVietEngine *engine);

/*
 * Configure the engine.  Any non-zero value enables the option.
 *
 *   macro_enabled       reserved for future macro support
 *   direct_w            type `w` as a normal letter instead of `ư`
 *   old_tone_placement  hóa/thúy instead of hoá/thuý
 *   vietnamese_mode     enable Vietnamese processing (off = pass through)
 */
void goviet_engine_set_options(GoVietEngine *engine, int macro_enabled,
                               int direct_w, int old_tone_placement,
                               int vietnamese_mode);

/*
 * Feed one Unicode code point.
 *
 * Returns GOVIET_RESULT_UPDATE when the preedit changed, or
 * GOVIET_RESULT_COMMIT when the previous composition must be committed and
 * `code_point` itself is a literal character (punctuation, whitespace, ...).
 * In the latter case goviet_engine_last_commit() holds the text to commit and
 * goviet_engine_preedit() holds the literal character.
 */
int goviet_engine_process_key(GoVietEngine *engine, uint32_t code_point);

/* Delete one grapheme from the composition.  Returns the new preedit. */
const char *goviet_engine_backspace(GoVietEngine *engine);

/* Current preedit (display form). */
const char *goviet_engine_preedit(GoVietEngine *engine);

/* Text committed by the last GOVIET_RESULT_COMMIT result. */
const char *goviet_engine_last_commit(GoVietEngine *engine);

/* Whether the engine currently has an active composition. */
int goviet_engine_is_composing(GoVietEngine *engine);

/*
 * Replace the composition with `text` and re-derive its display form.
 * Returns the new preedit.
 */
const char *goviet_engine_set_composing(GoVietEngine *engine, const char *text);

/* One-shot helpers.  The returned string must be freed with
 * goviet_string_free().  They return NULL on allocation failure. */
char *goviet_process(const char *raw);
char *goviet_adopt_word(const char *display);
void goviet_string_free(char *str);

#ifdef __cplusplus
}
#endif

#endif /* GOVIET_H */
