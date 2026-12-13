// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QJsonObject>

namespace Sheep {
QJsonObject globalSettings();
QString updateGlobalSettings(const QJsonObject& changes, bool busy);
}
