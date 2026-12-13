// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QJsonObject>

namespace Sheep {
QJsonObject skinLibrary(const QString& method, const QJsonObject& params, QString& error);
}
