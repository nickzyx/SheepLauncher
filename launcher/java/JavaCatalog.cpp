// SPDX-License-Identifier: GPL-3.0-only
// Shared catalog policy from Prism's InstallJavaDialog and JavaSettingsWidget.

#include "JavaCatalog.h"

#include <algorithm>

#include "Filter.h"
#include "meta/VersionList.h"
#include "minecraft/VersionFile.h"

namespace Java {
const QList<Provider>& providers()
{
    static const QList<Provider> s_entries{
        { .uid = mojangUid(), .key = "mojang", .icon = "mojang", .name = QT_TRANSLATE_NOOP("Java::InstallDialog", "Mojang") },
        { .uid = "net.adoptium.java", .key = "adoptium", .icon = "adoptium", .name = QT_TRANSLATE_NOOP("Java::InstallDialog", "Adoptium") },
        { .uid = "com.azul.java", .key = "azul", .icon = "azul", .name = QT_TRANSLATE_NOOP("Java::InstallDialog", "Azul Zulu") },
        // IBM still uses the AdoptOpenJDK infrastructure for its release metadata.
        {
            .uid = "com.ibm.java",
            .key = "ibm",
            .icon = "openj9_hex_custom",
            .name = QT_TRANSLATE_NOOP("Java::InstallDialog", "IBM Semeru Open"),
        },
    };
    return s_entries;
}

QStringList recommendedMajors(const Meta::VersionList& versions)
{
    QStringList labels;
    for (int i = 0; i < versions.count(); ++i) {
        labels.append(versions.data(versions.index(i, 0), BaseVersionList::JavaMajorRole).toString());
    }
    return labels;
}

QStringList recommendedMajors(const VersionFile& minecraft)
{
    QStringList labels;
    for (const auto major : minecraft.compatibleJavaMajors) {
        labels.append(QStringLiteral("Java %1").arg(major));
    }
    return labels;
}

QList<int> availableMajors(const Meta::VersionList& versions, const QStringList& recommendations)
{
    const auto matches = Filters::equalsAny(recommendations);
    QList<int> majors;
    for (int i = 0; i < versions.count(); ++i) {
        const auto index = versions.index(i, 0);
        if (!matches(versions.data(index, BaseVersionList::JavaMajorRole).toString())) {
            continue;
        }
        const auto id = versions.data(index, BaseVersionList::VersionIdRole).toString();
        if (id.startsWith("java")) {
            const auto major = id.mid(4).toInt();
            if (major > 0 && !majors.contains(major)) {
                majors.append(major);
            }
        }
    }
    std::ranges::sort(majors);
    return majors;
}

QList<int> pinnableMajors(const QVariantMap& pins, const Meta::VersionList& versions)
{
    QList<int> majors{ 8, 17, 21, 25 };
    for (const auto& key : pins.keys()) {
        const auto major = key.toInt();
        if (major > 0 && !majors.contains(major)) {
            majors.append(major);
        }
    }
    for (const auto major : availableMajors(versions)) {
        if (!majors.contains(major)) {
            majors.append(major);
        }
    }
    std::ranges::sort(majors);
    return majors;
}
}  // namespace Java
