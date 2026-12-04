/*
 * SPDX-License-Identifier: AGPL-3.0-or-later
 *
 * fcitx5 addon for the GoViet Vietnamese Telex engine.
 */
#ifndef _FCITX5_GOVIET_GOVIET_IM_H_
#define _FCITX5_GOVIET_GOVIET_IM_H_

#include <memory>
#include <fcitx-config/configuration.h>
#include <fcitx-config/enum.h>
#include <fcitx-config/iniparser.h>
#include <fcitx-config/rawconfig.h>
#include <fcitx-utils/i18n.h>
#include <fcitx/addonfactory.h>
#include <fcitx/addonmanager.h>
#include <fcitx/inputcontextproperty.h>
#include <fcitx/inputmethodengine.h>
#include <fcitx/instance.h>

namespace fcitx {

enum class GovietPreeditStyle { None, Underline, Highlight };
FCITX_CONFIG_ENUM_NAME_WITH_I18N(GovietPreeditStyle, N_("None"),
                                 N_("Underline"), N_("Highlight"));

FCITX_CONFIGURATION(
    GovietConfig,
    Option<bool> vietnameseMode{this, "VietnameseMode",
                                _("Enable Vietnamese input"), true};
    Option<bool> directW{this, "DirectW",
                         _("Type w as a normal letter instead of ư"), false};
    Option<bool> oldTonePlacement{this, "OldTonePlacement",
                                  _("Old tone placement (hóa instead of hoá)"),
                                  false};
    Option<bool> surroundingText{
        this, "SurroundingText",
        _("Continue an existing Vietnamese word from surrounding text"), false};
    OptionWithAnnotation<GovietPreeditStyle, GovietPreeditStyleI18NAnnotation>
        preeditStyle{this, "PreeditStyle", _("Preedit style"),
                     GovietPreeditStyle::Underline};);

class GovietState;

class GovietEngine final : public InputMethodEngine {
public:
    explicit GovietEngine(Instance *instance);
    ~GovietEngine() override;

    const Configuration *getConfig() const override { return &config_; }
    void setConfig(const RawConfig &config) override;
    void reloadConfig() override;
    void save() override {}

    void activate(const InputMethodEntry &entry,
                  InputContextEvent &event) override;
    void deactivate(const InputMethodEntry &entry,
                    InputContextEvent &event) override;
    void keyEvent(const InputMethodEntry &entry, KeyEvent &keyEvent) override;
    void reset(const InputMethodEntry &entry,
               InputContextEvent &event) override;

    GovietConfig &config() { return config_; }
    FactoryFor<GovietState> &factory() { return factory_; }
    Instance *instance() { return instance_; }

private:
    void populateConfig();

    Instance *instance_;
    GovietConfig config_;
    FactoryFor<GovietState> factory_;
};

class GovietFactory final : public AddonFactory {
public:
    AddonInstance *create(AddonManager *manager) override {
        return new GovietEngine(manager->instance());
    }
};

} // namespace fcitx

#endif // _FCITX5_GOVIET_GOVIET_IM_H_
