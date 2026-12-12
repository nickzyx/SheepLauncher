// SPDX-License-Identifier: GPL-3.0-only

#pragma once

#include <QMap>
#include <QSize>
#include <QStringList>

struct MinecraftLaunchOptions {
    bool headless = false;
    QString javaPath;
    QStringList javaArguments;
    QMap<QString, QString> environment;
    QSize windowSize;
};
