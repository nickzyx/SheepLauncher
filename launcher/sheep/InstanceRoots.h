// SPDX-License-Identifier: GPL-3.0-only
#pragma once

#include <QDir>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QSet>

namespace Sheep {
// Never let a persisted preference attach another launcher's library to Sheep.
// Validate before InstanceList creates directories or installs filesystem watchers.
inline bool validInstanceRoots(const QString& primary, const QString& extra)
{
    const auto dirs = QJsonDocument::fromJson(extra.toUtf8());
    if (!dirs.isArray() || dirs.array().size() > 128) {
        return false;
    }
    const QDir data(QDir::current().canonicalPath());
    const QSet<QString> reserved{ "assets", "cache", "libraries", "meta", "logs", "icons", "java", "skins", "mods", "instance-template" };
    QStringList seen;
    auto paths = dirs.array();
    paths.prepend(primary);
    for (const auto& value : paths) {
        if (!value.isString() || value.toString().trimmed().isEmpty() || value.toString().split('/').contains("..")) {
            return false;
        }
        const QString relative = data.relativeFilePath(QDir::cleanPath(data.absoluteFilePath(value.toString())));
        const auto parts = relative.split('/');
        if (relative == "." || relative.startsWith('.') || reserved.contains(parts.first().toLower())) {
            return false;
        }
        for (const auto& other : seen) {
            if (other == relative || other.startsWith(relative + '/') || relative.startsWith(other + '/')) {
                return false;
            }
        }
        seen << relative;
        QString path = data.path();
        for (const auto& part : parts) {
            path += '/' + part;
            const QFileInfo info(path);
            if (info.isSymLink() || (info.exists() && !info.isDir()) || QFileInfo::exists(path + "/instance.cfg")) {
                return false;
            }
        }
    }
    return true;
}
}  // namespace Sheep
