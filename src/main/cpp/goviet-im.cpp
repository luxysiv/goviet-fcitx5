/*
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * fcitx5 addon for the GoViet Vietnamese Telex engine.
 *
 * The actual Telex state machine lives in the `goviet-core` Rust crate and is
 * reached through the small C ABI declared in `engine/include/goviet.h`.
 */
#include "goviet-im.h"

#include "goviet.h"

#include <fcitx-utils/capabilityflags.h>
#include <fcitx-utils/key.h>
#include <fcitx-utils/keysym.h>
#include <fcitx-utils/textformatflags.h>
#include <fcitx-utils/utf8.h>
#include <fcitx/event.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputcontextmanager.h>
#include <fcitx/inputpanel.h>
#include <fcitx/surroundingtext.h>
#include <fcitx/text.h>
#include <fcitx/userinterface.h>

#include <cstdint>
#include <memory>
#include <string>
#include <vector>

namespace fcitx {
namespace {

constexpr size_t MAX_ADOPT_CHARS = 64;

/// ASCII letters are what a physical / virtual keyboard produces as input.
bool isEngineLetter(uint32_t c) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z');
}

/// Characters that may appear in a Vietnamese word already present in the
/// client's text.  Includes Latin-1 / Latin Extended / Latin Extended
/// Additional (where Vietnamese lives) and combining marks for decomposed text.
bool isWordChar(uint32_t c) {
    return isEngineLetter(c) || (c >= 0x00C0 && c <= 0x024F) ||
           (c >= 0x1E00 && c <= 0x1EFF) || (c >= 0x0300 && c <= 0x036F);
}

bool isNavigationKey(KeySym sym) {
    return (sym >= FcitxKey_Home && sym <= FcitxKey_Insert) ||
           (sym >= FcitxKey_KP_Home && sym <= FcitxKey_KP_Delete);
}

struct EngineDeleter {
    void operator()(GoVietEngine *engine) const { goviet_engine_free(engine); }
};

using EnginePtr = std::unique_ptr<GoVietEngine, EngineDeleter>;

std::string toStdString(const char *str) {
    return str ? std::string(str) : std::string();
}

} // namespace

class GovietState final : public InputContextProperty {
public:
    GovietState(GovietEngine *engine, InputContext *ic)
        : engine_(engine), ic_(ic), rust_(goviet_engine_new()) {
        syncOptions();
    }

    void syncOptions() {
        auto &config = engine_->config();
        goviet_engine_set_options(
            rust_.get(), /*macro_enabled=*/0, *config.directW ? 1 : 0,
            *config.oldTonePlacement ? 1 : 0, *config.vietnameseMode ? 1 : 0);
        if (!*config.vietnameseMode && isComposing()) {
            commit();
        }
    }

    void keyEvent(KeyEvent &keyEvent);

    void commit() {
        if (!isComposing()) {
            return;
        }
        std::string text = toStdString(goviet_engine_preedit(rust_.get()));
        goviet_engine_reset(rust_.get());
        if (!text.empty()) {
            ic_->commitString(text);
        }
        clearPreedit();
    }

    void reset() {
        goviet_engine_reset(rust_.get());
        clearPreedit();
    }

    void updatePreedit() {
        std::string text = toStdString(goviet_engine_preedit(rust_.get()));
        auto &inputPanel = ic_->inputPanel();
        inputPanel.reset();

        if (!text.empty()) {
            const bool useClientPreedit =
                ic_->capabilityFlags().test(CapabilityFlag::Preedit);
            TextFormatFlags formatFlags = TextFormatFlag::NoFlag;
            size_t cursor = text.size();
            if (useClientPreedit) {
                switch (*engine_->config().preeditStyle) {
                case GovietPreeditStyle::None:
                    formatFlags = TextFormatFlag::NoFlag;
                    break;
                case GovietPreeditStyle::Underline:
                    formatFlags = TextFormatFlag::Underline;
                    break;
                case GovietPreeditStyle::Highlight:
                    formatFlags = TextFormatFlag::HighLight;
                    cursor = 0;
                    break;
                }
            }
            Text preedit(text, formatFlags);
            preedit.setCursor(cursor);
            if (useClientPreedit) {
                inputPanel.setClientPreedit(preedit);
            } else {
                inputPanel.setPreedit(preedit);
            }
        }
        ic_->updatePreedit();
        ic_->updateUserInterface(UserInterfaceComponent::InputPanel);
    }

private:
    bool isComposing() const {
        return goviet_engine_is_composing(rust_.get()) != 0;
    }

    void clearPreedit() {
        ic_->inputPanel().reset();
        ic_->updatePreedit();
        ic_->updateUserInterface(UserInterfaceComponent::InputPanel);
    }

    void feed(uint32_t codePoint) {
        const int result = goviet_engine_process_key(rust_.get(), codePoint);
        switch (result) {
        case GOVIET_RESULT_UPDATE:
            updatePreedit();
            break;
        case GOVIET_RESULT_COMMIT: {
            // The previous composition is finished; the key itself is a
            // literal character (space, punctuation, digit, ...).
            std::string text =
                toStdString(goviet_engine_last_commit(rust_.get()));
            std::string literal =
                toStdString(goviet_engine_preedit(rust_.get()));
            goviet_engine_reset(rust_.get());
            if (!text.empty()) {
                ic_->commitString(text);
            }
            if (!literal.empty()) {
                ic_->commitString(literal);
            }
            clearPreedit();
            break;
        }
        default:
            break;
        }
    }

    void backspace(KeyEvent &keyEvent) {
        if (!isComposing()) {
            // Nothing to delete in the preedit: let the client handle it.
            return;
        }
        keyEvent.filterAndAccept();
        const std::string display =
            toStdString(goviet_engine_backspace(rust_.get()));
        if (display.empty()) {
            clearPreedit();
        } else {
            updatePreedit();
        }
    }

    /// Continue a Vietnamese word that is already in the client text (for
    /// example after re-positioning the cursor).  Returns true when an
    /// existing word was taken over into the preedit.
    bool tryAdoptSurrounding() {
        if (!*engine_->config().surroundingText) {
            return false;
        }
        if (!ic_->capabilityFlags().test(CapabilityFlag::SurroundingText)) {
            return false;
        }
        auto &surrounding = ic_->surroundingText();
        if (!surrounding.isValid() || !surrounding.selectedText().empty()) {
            return false;
        }
        const auto &text = surrounding.text();
        const size_t cursor = surrounding.cursor();
        const size_t length = utf8::lengthValidated(text);
        if (length == utf8::INVALID_LENGTH || cursor == 0 || cursor > length) {
            return false;
        }

        // Only look at the last MAX_ADOPT_CHARS characters to stay O(1).
        const size_t startChar =
            cursor > MAX_ADOPT_CHARS ? cursor - MAX_ADOPT_CHARS : 0;
        auto tailBegin = utf8::nextNChar(text.begin(), startChar);
        auto cursorIt = utf8::nextNChar(text.begin(), cursor);

        std::vector<uint32_t> chars;
        chars.reserve(cursor - startChar);
        for (auto it = tailBegin; it != cursorIt;) {
            uint32_t chr;
            it = utf8::getNextChar(it, cursorIt, &chr);
            if (!utf8::isValidChar(chr)) {
                return false;
            }
            chars.push_back(chr);
        }

        size_t first = chars.size();
        bool hasNonAscii = false;
        while (first > 0 && isWordChar(chars[first - 1])) {
            if (chars[first - 1] > 0x7F) {
                hasNonAscii = true;
            }
            --first;
        }
        if (first == chars.size() || !hasNonAscii) {
            return false;
        }

        const size_t wordLength = chars.size() - first;
        auto wordBegin = utf8::nextNChar(tailBegin, first);
        const std::string word(wordBegin, cursorIt);

        char *rawPtr = goviet_adopt_word(word.c_str());
        if (!rawPtr) {
            return false;
        }
        std::string raw(rawPtr);
        goviet_string_free(rawPtr);
        if (raw.empty()) {
            return false;
        }

        goviet_engine_set_composing(rust_.get(), raw.c_str());
        ic_->deleteSurroundingText(-static_cast<int>(wordLength),
                                   static_cast<unsigned int>(wordLength));
        updatePreedit();
        return true;
    }

    GovietEngine *engine_;
    InputContext *ic_;
    EnginePtr rust_;
};

void GovietState::keyEvent(KeyEvent &keyEvent) {
    if (keyEvent.isRelease()) {
        return;
    }

    const Key key = keyEvent.key();
    const KeyStates states = key.states();
    const KeySym sym = key.sym();

    // Leave shortcuts (Ctrl/Alt/Super/...) alone, but flush our composition
    // first so no text is lost.
    if (states.testAny(KeyState::Ctrl_Alt) || states.testAny(KeyState::Super) ||
        states.testAny(KeyState::Hyper) || states.testAny(KeyState::Meta)) {
        commit();
        return;
    }

    if (sym == FcitxKey_BackSpace) {
        backspace(keyEvent);
        return;
    }

    if (sym == FcitxKey_Return || sym == FcitxKey_KP_Enter ||
        sym == FcitxKey_Tab || sym == FcitxKey_Escape ||
        sym == FcitxKey_Delete || isNavigationKey(sym)) {
        commit();
        return;
    }

    const uint32_t codePoint = Key::keySymToUnicode(sym);
    // Modifier keys, function keys, dead keys, ...
    if (codePoint == 0 || codePoint < 0x20 || codePoint == 0x7F) {
        return;
    }

    const bool letter = isEngineLetter(codePoint);

    // "Vietnamese input" off means act as a plain keyboard: flush anything we
    // were composing and let the key reach the client untouched.
    if (!*engine_->config().vietnameseMode) {
        if (isComposing()) {
            commit();
        }
        return;
    }

    if (!isComposing() && !letter) {
        // Digits, punctuation, space, ... act normally when we are not
        // composing anything.
        return;
    }

    if (!isComposing() && letter) {
        tryAdoptSurrounding();
    }

    if (isComposing() && !letter) {
        // Commit the finished word, then insert the literal character.
        keyEvent.filterAndAccept();
        commit();
        ic_->commitString(utf8::UCS4ToUTF8(codePoint));
        return;
    }

    keyEvent.filterAndAccept();
    feed(codePoint);
}

GovietEngine::GovietEngine(Instance *instance)
    : instance_(instance), factory_([this](InputContext &ic) {
          return new GovietState(this, &ic);
      }) {
    instance_->inputContextManager().registerProperty("goviet-state",
                                                      &factory_);
    reloadConfig();
}

GovietEngine::~GovietEngine() = default;

void GovietEngine::setConfig(const RawConfig &config) {
    config_.load(config, true);
    safeSaveAsIni(config_, "conf/goviet.conf");
    populateConfig();
}

void GovietEngine::reloadConfig() {
    readAsIni(config_, "conf/goviet.conf");
    populateConfig();
}

void GovietEngine::populateConfig() {
    instance_->inputContextManager().foreach([this](InputContext *ic) {
        auto *state = ic->propertyFor(&factory_);
        state->syncOptions();
        return true;
    });
}

void GovietEngine::activate(const InputMethodEntry & /*entry*/,
                            InputContextEvent & /*event*/) {}

void GovietEngine::deactivate(const InputMethodEntry & /*entry*/,
                              InputContextEvent &event) {
    auto *state = event.inputContext()->propertyFor(&factory_);
    if (event.type() == EventType::InputContextSwitchInputMethod) {
        state->commit();
    }
    state->reset();
}

void GovietEngine::keyEvent(const InputMethodEntry & /*entry*/,
                            KeyEvent &keyEvent) {
    auto *state = keyEvent.inputContext()->propertyFor(&factory_);
    state->keyEvent(keyEvent);
}

void GovietEngine::reset(const InputMethodEntry & /*entry*/,
                         InputContextEvent &event) {
    auto *state = event.inputContext()->propertyFor(&factory_);
    state->reset();
}

} // namespace fcitx

FCITX_ADDON_FACTORY_V2(goviet, fcitx::GovietFactory)
