#pragma once

#include <QJsonObject>
#include <functional>

#include "minecraft/MinecraftInstance.h"
class QObject;

namespace Sheep {

void instanceUpload(MinecraftInstance* instance,
                    const QJsonObject& params,
                    bool publish,
                    QObject* owner,
                    std::function<void(QJsonObject, QString)> reply);

}
