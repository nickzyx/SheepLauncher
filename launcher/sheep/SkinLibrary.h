// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QJsonObject>
#include <functional>

namespace Sheep {
void downloadSkin(const QObject* owner, const QJsonObject& params, const std::function<void(QJsonObject, const QString&)>& reply);
QJsonObject skinLibrary(const QString& method, const QJsonObject& params, QString& error);
}  // namespace Sheep
