// SPDX-License-Identifier: GPL-3.0-only

#pragma once

#include <QHash>
#include <QSet>
#include <algorithm>
#include <cstdint>

#include <expected>
#include <span>

#include "modplatform/ModIndex.h"

namespace Sheep::InstanceDownloadPolicy {

inline bool allowedRelease(std::span<const ModPlatform::IndexedVersionType> releaseTypes, const ModPlatform::IndexedVersion& version)
{
    return releaseTypes.empty() || std::ranges::find(releaseTypes, version.versionType) != releaseTypes.end();
}

struct InstalledHashes {
    QHash<QString, int> enabled;
    QSet<QString> disabled;
    QHash<QString, QString> filenames;
};

struct DependencySelection {
    const ModPlatform::IndexedVersion* version;
    bool installed;
};

enum class DependencyError : std::uint8_t { InstalledConflict, Unavailable };

inline std::expected<DependencySelection, DependencyError> selectDependency(const QList<ModPlatform::IndexedVersion>& versions,
                                                                            const QString& versionId,
                                                                            std::span<const ModPlatform::IndexedVersionType> releaseTypes,
                                                                            const InstalledHashes& hashes)
{
    const ModPlatform::IndexedVersion* installed = nullptr;
    const ModPlatform::IndexedVersion* download = nullptr;
    QString installedHash;
    for (const auto& item : versions) {
        const bool matches = versionId.isEmpty() || item.fileId.toString() == versionId;
        const auto hash = item.hash.toLower();
        const auto copies = hashes.enabled.value(hash);
        if (hashes.disabled.contains(hash) || copies > 1 || ((copies != 0) && !installedHash.isEmpty() && hash != installedHash)) {
            return std::unexpected(DependencyError::InstalledConflict);
        }
        if (copies != 0) {
            installedHash = hash;
            if (matches && !installed) {
                installed = &item;
            }
        } else if (matches && !download && (!versionId.isEmpty() || allowedRelease(releaseTypes, item))) {
            download = &item;
        }
    }
    if (installed) {
        return DependencySelection{ .version = installed, .installed = true };
    }
    if (!installedHash.isEmpty()) {
        return std::unexpected(DependencyError::InstalledConflict);
    }
    if (download) {
        return DependencySelection{ .version = download, .installed = false };
    }
    return std::unexpected(DependencyError::Unavailable);
}

}  // namespace Sheep::InstanceDownloadPolicy
