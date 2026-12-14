// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QStringList>
#include <QVariantMap>

#include "meta/VersionList.h"
#include "minecraft/VersionFile.h"

namespace Java {
struct Provider {
    QString uid;
    QString key;
    QString icon;
    const char* name;
};

inline QString mojangUid()
{
    return QStringLiteral("net.minecraft.java");
}
const QList<Provider>& providers();
QStringList recommendedMajors(const Meta::VersionList& versions);
QStringList recommendedMajors(const VersionFile& minecraft);
QList<int> availableMajors(const Meta::VersionList& versions, const QStringList& recommendations = {});
QList<int> pinnableMajors(const QVariantMap& pins, const Meta::VersionList& versions);
}  // namespace Java
