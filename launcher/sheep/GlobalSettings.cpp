// SPDX-License-Identifier: GPL-3.0-only
#include "GlobalSettings.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QSet>
#include <QUrl>

#include "Application.h"
#include "BuildConfig.h"
#include "FileSystem.h"
#include "HardwareInfo.h"
#include "InstanceList.h"
#include "InstanceRoots.h"
#include "JavaCommon.h"
#include "net/NetUtils.h"
#include "settings/Setting.h"
#include "settings/SettingsObject.h"

namespace Sheep {
namespace {
// Only export options owned by the settings pages. No account, session or
// window state is available through this interface.
const QSet<QString> keys{
    "NumberOfConcurrentTasks", "NumberOfConcurrentDownloads", "NetworkRetryLimit", "RequestTimeout",
    "InstanceDir", "AdditionalInstanceDirs", "CentralModsDir", "IconsDir", "DownloadsDir", "SkinsDir", "JavaDir", "TemplateDir",
    "DownloadsDirWatchRecursive", "MoveModsFromDownloadsDir", "InstSortMode", "InstRenamingMode", "EditInstanceOnDoubleClick",
    "ModMetadataDisabled", "ModDependenciesDisabled", "ShowModIncompat", "SkipModpackUpdatePrompt",
    "DownloadGameFilesDuringInstanceCreation", "ModUpdateReleaseTypes", "UseSystemLocale",
    "ConsoleMaxLines", "ConsoleOverflowStop", "ShowConsole", "AutoCloseConsole", "ShowConsoleOnError", "LogPrePostOutput",
    "LaunchMaximized", "MinecraftWinWidth", "MinecraftWinHeight", "CloseAfterLaunch", "QuitAfterGameStop",
    "ShowGameTime", "ShowGlobalGameTime", "RecordGameTime", "ShowGameTimeWithoutDays", "OnlineFixes",
    "UseNativeGLFW", "UseNativeOpenAL", "UseNativeSDL", "CustomGLFWPath", "CustomOpenALPath", "CustomSDLPath",
    "PreLoadCommand", "PreLaunchCommand", "WrapperCommand", "PostExitCommand", "Env",
    "IgnoreJavaCompatibility", "IgnoreJavaWizard", "AutomaticJavaSwitch", "AutomaticJavaDownload", "AutomaticJavaUpdate",
    "LowMemWarning", "MinMemAlloc", "MaxMemAlloc", "JvmArgs", "PinnedJavaPaths",
    "PastebinType", "PastebinCustomAPIBase", "FallbackMRBlockedMods", "MetaURLOverride", "ResourceURLOverride",
    "LegacyFMLLibsURLOverride", "UserAgentOverride", "MSAClientIDOverride", "FlameKeyOverride", "ModrinthToken",
    "TechnicClientID", "JsonEditor", "JProfilerPath", "JProfilerPort", "JVisualVMPath", "WorldTools",
    "ProxyType", "ProxyAddr", "ProxyPort", "ProxyUser", "ProxyPass"
};
const QSet<QString> secrets{ "ProxyPass", "FlameKeyOverride", "ModrinthToken" };
const QHash<QString, QPair<int,int>> ranges{
    {"NumberOfConcurrentTasks", {1, 99}}, {"NumberOfConcurrentDownloads", {1, 99}},
    {"NetworkRetryLimit", {0, 99}}, {"RequestTimeout", {0, 99}},
    {"ConsoleMaxLines", {10000, 1000000}}, {"MinecraftWinWidth", {1, 65536}}, {"MinecraftWinHeight", {1, 65536}},
    {"MinMemAlloc", {8, 1048576}}, {"MaxMemAlloc", {8, 1048576}}, {"ProxyPort", {0, 65535}},
    {"JProfilerPort", {1, 65535}}, {"PastebinType", {0,3}}
};
const QHash<QString, QStringList> choices{
    {"ProxyType", {"None", "Default", "HTTP", "SOCKS5"}},
    {"InstSortMode", {"Name", "LastLaunch", "Playtime"}},
    {"InstRenamingMode", {"AskEverytime", "PhysicalDir", "MetadataOnly"}}
};
}

QJsonObject globalSettings(bool checkPinnedJava)
{
    auto* settings = APPLICATION->settings();
    QJsonObject values;
    for (const auto& key : keys) {
        const auto setting = settings->getSetting(key);
        if (!setting)
            continue;
        const auto value = setting->get();
        if (secrets.contains(key))
            values.insert(key, value.toString().isEmpty() ? QStringLiteral("") : QStringLiteral("••••••••"));
        else if (setting->defValue().typeId() == QMetaType::Bool)
            values.insert(key, value.toBool() ? "true" : "false");
        else
            values.insert(key, value.toString());
    }
    values.insert("JavaPath", settings->get("JavaPath").toString());
    QJsonObject snapshot{
        { "values", values },
        { "javaDownloader", BuildConfig.JAVA_DOWNLOADER_ENABLED },
        { "systemMemoryMiB", static_cast<double>(HardwareInfo::totalRamMiB()) },
    };
    if (checkPinnedJava) {
        // Resolve the saved text exactly as AutoInstallJava does, without rewriting the pins.
        const auto pins = QJsonDocument::fromJson(values.value("PinnedJavaPaths").toString().toUtf8()).object();
        QJsonObject resolved;
        for (auto it = pins.begin(); it != pins.end(); ++it) {
            const auto path = it.value().toString();
            if (!path.isEmpty()) {
                resolved.insert(it.key(), !FS::ResolveExecutable(path).isNull());
            }
        }
        snapshot.insert("pinnedJavaResolved", resolved);
    }
    return snapshot;
}

QString updateGlobalSettings(const QJsonObject& changes, bool busy)
{
    auto* settings = APPLICATION->settings();
    if (busy && changes.contains("JavaDir"))
        return QStringLiteral("Finish active launches, instance operations and Java downloads before changing the Java folder.");
    QMap<QString, QVariant> validated;
    bool proxy = false;
    for (auto it = changes.begin(); it != changes.end(); ++it) {
        auto key = it.key();
        if (!keys.contains(key) || !it.value().isString() || !settings->getSetting(key))
            return QStringLiteral("Unsupported global setting or value type.");
        const auto value = it.value().toString();
        if (value.contains(QChar::Null) || value.size() > 131072)
            return QStringLiteral("Invalid value for %1.").arg(key);
        if (secrets.contains(key) && value == QStringLiteral("••••••••"))
            continue;
        proxy |= key.startsWith("Proxy");
        if (ranges.contains(key)) {
            bool ok = false;
            const auto number = value.toInt(&ok);
            const auto range = ranges.value(key);
            if (!ok || number < range.first || number > range.second)
                return QStringLiteral("%1 must be between %2 and %3.").arg(key).arg(range.first).arg(range.second);
            validated.insert(key, number);
        } else if (settings->getSetting(key)->defValue().typeId() == QMetaType::Bool) {
            if (value != "true" && value != "false")
                return QStringLiteral("Choose on or off for %1.").arg(key);
            validated.insert(key, value == "true");
        } else {
            if (choices.contains(key) && !choices.value(key).contains(value))
                return QStringLiteral("Unknown choice for %1.").arg(key);
            if ((key == "Env" || key == "PinnedJavaPaths" || key == "WorldTools") && !QJsonDocument::fromJson(value.toUtf8()).isObject())
                return QStringLiteral("Invalid configuration for %1.").arg(key);
            if (key == "ModUpdateReleaseTypes" && !QJsonDocument::fromJson(value.toUtf8()).isArray())
                return QStringLiteral("Invalid release types.");
            if (key.endsWith("URLOverride") && !value.isEmpty()) {
                const QUrl url(value);
                if (!url.isValid() || url.host().isEmpty() || (url.scheme() != "http" && url.scheme() != "https"))
                    return QStringLiteral("Enter an HTTP or HTTPS URL for %1.").arg(key);
                validated.insert(key, Net::normalizeServerUrl(url));
                continue;
            }
            if (key == "JvmArgs") {
                const auto args = JavaCommon::normalizeJvmArgs(value);
                if (const auto problem = JavaCommon::jvmArgsError(args); !problem.isEmpty())
                    return problem;
                validated.insert(key, args);
                continue;
            }
            validated.insert(key, value);
        }
    }
    auto effective = [&](const QString& key) { return validated.value(key, settings->get(key)); };
    if ((changes.contains("MaxMemAlloc") || changes.contains("MinMemAlloc")) &&
        effective("MinMemAlloc").toInt() > effective("MaxMemAlloc").toInt())
        return QStringLiteral("Minimum memory cannot exceed maximum memory.");
    if (busy && changes.contains("TemplateDir"))
        return QStringLiteral("Finish instance operations before changing the template directory.");
    const bool updateRoots = changes.contains("InstanceDir") || changes.contains("AdditionalInstanceDirs");
    if (updateRoots) {
        if (busy)
            return QStringLiteral("Stop active games and finish instance operations before changing instance folders.");
        if (!validInstanceRoots(effective("InstanceDir").toString(), effective("AdditionalInstanceDirs").toString()))
            return QStringLiteral("Choose separate, non-linked instance folders inside the Sheep data folder.");
    }
    {
        const SettingsObject::Lock lock(settings);
        for (auto it = validated.begin(); it != validated.end(); ++it)
            settings->set(it.key(), it.value());
    }
    if (updateRoots) {
        auto* list = APPLICATION->instances();
        const auto primary = settings->getSetting("InstanceDir");
        list->on_InstFolderChanged(*primary, primary->get());
        list->loadList();
    }
    if (proxy) {
        APPLICATION->updateProxySettings(settings->get("ProxyType").toString(), settings->get("ProxyAddr").toString(),
            settings->get("ProxyPort").toInt(), settings->get("ProxyUser").toString(), settings->get("ProxyPass").toString());
    }
    return {};
}
}
