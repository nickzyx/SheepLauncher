// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QJsonArray>
#include <QJsonObject>

class QImage;

namespace Sheep {

QJsonArray customInstanceIcons();
bool isCustomInstanceIcon(const QString& key);
QImage loadCustomInstanceIcon(const QString& key);
QJsonObject instanceIcons(const QString& method, const QJsonObject& params, QString& error);

}
