// SPDX-License-Identifier: GPL-3.0-only

#include "InstanceSettings.h"

#include <QDir>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QSet>
#include <algorithm>
#include <utility>

#include "Application.h"
#include "FileSystem.h"
#include "JavaCommon.h"
#include "Json.h"
#include "java/JavaChecker.h"
#include "java/JavaUtils.h"
#include "minecraft/MinecraftInstance.h"
#include "minecraft/ModLoaderType.h"
#include "minecraft/PackProfile.h"
#include "settings/Setting.h"
#include "settings/SettingsObject.h"

namespace Sheep {
namespace {

QString tr(const char* text)
{
    return QCoreApplication::translate("InstanceSettings", text);
}

enum class Kind { Flag, Text, JavaPath, JavaArguments, WindowDimension, Memory, Environment, Loaders, LatestType, Target, World };

struct Field {
    const char* key;
    Kind kind;
    const char* gate = nullptr;
};

constexpr Field fields[] = {
    {"OverrideJavaLocation", Kind::Flag},
    {"JavaPath", Kind::JavaPath, "OverrideJavaLocation"},
    {"IgnoreJavaCompatibility", Kind::Flag, "OverrideJavaLocation"},
    {"OverrideJavaArgs", Kind::Flag},
    {"JvmArgs", Kind::JavaArguments, "OverrideJavaArgs"},
    {"OverrideMemory", Kind::Flag},
    {"MinMemAlloc", Kind::Memory, "OverrideMemory"},
    {"MaxMemAlloc", Kind::Memory, "OverrideMemory"},
    {"LowMemWarning", Kind::Flag, "OverrideMemory"},
    {"OverrideWindow", Kind::Flag},
    {"LaunchMaximized", Kind::Flag, "OverrideWindow"},
    {"MinecraftWinWidth", Kind::WindowDimension, "OverrideWindow"},
    {"MinecraftWinHeight", Kind::WindowDimension, "OverrideWindow"},
    {"CloseAfterLaunch", Kind::Flag, "OverrideWindow"},
    {"QuitAfterGameStop", Kind::Flag, "OverrideWindow"},
    {"OverrideConsole", Kind::Flag},
    {"ShowConsole", Kind::Flag, "OverrideConsole"},
    {"ShowConsoleOnError", Kind::Flag, "OverrideConsole"},
    {"AutoCloseConsole", Kind::Flag, "OverrideConsole"},
    {"LogPrePostOutput", Kind::Flag, "OverrideConsole"},
    {"OverrideCommands", Kind::Flag},
    {"PreLoadCommand", Kind::Text, "OverrideCommands"},
    {"PreLaunchCommand", Kind::Text, "OverrideCommands"},
    {"WrapperCommand", Kind::Text, "OverrideCommands"},
    {"PostExitCommand", Kind::Text, "OverrideCommands"},
    {"OverrideEnv", Kind::Flag},
    {"Env", Kind::Environment, "OverrideEnv"},
    {"OverrideNativeWorkarounds", Kind::Flag},
    {"UseNativeOpenAL", Kind::Flag, "OverrideNativeWorkarounds"},
    {"CustomOpenALPath", Kind::Text, "OverrideNativeWorkarounds"},
    {"UseNativeGLFW", Kind::Flag, "OverrideNativeWorkarounds"},
    {"CustomGLFWPath", Kind::Text, "OverrideNativeWorkarounds"},
    {"UseNativeSDL", Kind::Flag, "OverrideNativeWorkarounds"},
    {"CustomSDLPath", Kind::Text, "OverrideNativeWorkarounds"},
    {"OverridePerformance", Kind::Flag},
    {"EnableFeralGamemode", Kind::Flag, "OverridePerformance"},
    {"EnableMangoHud", Kind::Flag, "OverridePerformance"},
    {"UseDiscreteGpu", Kind::Flag, "OverridePerformance"},
    {"UseZink", Kind::Flag, "OverridePerformance"},
    {"OverrideGameTime", Kind::Flag},
    {"ShowGameTime", Kind::Flag, "OverrideGameTime"},
    {"RecordGameTime", Kind::Flag, "OverrideGameTime"},
    {"CountGameTime", Kind::Flag, "OverrideGameTime"},
    {"OverrideLegacySettings", Kind::Flag},
    {"OnlineFixes", Kind::Flag, "OverrideLegacySettings"},
    {"JoinServerOnLaunch", Kind::Flag},
    {"JoinServerOnLaunchAddress", Kind::Target, "JoinServerOnLaunch"},
    {"JoinWorldOnLaunch", Kind::World, "JoinServerOnLaunch"},
    {"GlobalDataPacksEnabled", Kind::Flag},
    {"GlobalDataPacksPath", Kind::Text, "GlobalDataPacksEnabled"},
    {"OverrideModDownloadLoaders", Kind::Flag},
    {"ModDownloadLoaders", Kind::Loaders, "OverrideModDownloadLoaders"},
    {"UseLatestMinecraftVersion", Kind::Flag},
    {"UseLatestMinecraftVersionType", Kind::LatestType},
};

const Field* settingField(const QString& key)
{
    const auto it = std::ranges::find_if(fields, [&key](const Field& field) { return key == QLatin1StringView(field.key); });
    return it == std::end(fields) ? nullptr : it;
}

QJsonValue toJson(Kind kind, const QVariant& value)
{
    switch (kind) {
        case Kind::Flag:
            return value.toBool();
        case Kind::WindowDimension:
        case Kind::Memory:
            return value.toInt();
        case Kind::Environment: {
            QJsonObject env;
            const auto variables = Json::toMap(value.toString());
            for (auto it = variables.cbegin(); it != variables.cend(); ++it) {
                env.insert(it.key(), it.value().toString());
            }
            return env;
        }
        case Kind::Loaders:
            return QJsonArray::fromStringList(Json::toStringList(value.toString()));
        case Kind::LatestType:
            return value.toString() == "release" ? QStringLiteral("release") : QStringLiteral("any");
        default:
            return value.toString();
    }
}

QVariant toSetting(Kind kind, const QJsonValue& value)
{
    if (kind == Kind::Environment)
        return QString::fromUtf8(QJsonDocument(value.toObject()).toJson(QJsonDocument::Compact));
    if (kind == Kind::Loaders)
        return QString::fromUtf8(QJsonDocument(value.toArray()).toJson(QJsonDocument::Compact));
    return value.toVariant();
}

bool safeText(const QJsonValue& value, qsizetype maxBytes = 64 * 1024)
{
    const auto text = value.toString();
    return value.isString() && !text.contains(QChar::Null) && text.toUtf8().size() <= maxBytes;
}

bool singleLine(const QString& value)
{
    return !value.contains(u'\r') && !value.contains(u'\n');
}

QString resolveJava(const QString& path)
{
    const QFileInfo file(FS::ResolveExecutable(path));
    if (!file.isFile() || !file.isExecutable())
        return {};
#ifdef Q_OS_MACOS
    const auto canonical = file.canonicalFilePath();
    // Apple’s compatibility stubs can open a system Java-installation dialog.
    if (canonical == "/usr/bin/java" || canonical.startsWith("/System/Library/Frameworks/JavaVM.framework/"))
        return {};
#endif
    return file.absoluteFilePath();
}

QString validate(Kind kind, QJsonValue& value)
{
    switch (kind) {
        case Kind::Flag:
            return value.isBool() ? QString{} : tr("Expected a boolean.");
        case Kind::WindowDimension:
            return value.toInt() >= 1 && value.toInt() <= 65536 ? QString{} : tr("Enter a whole number between 1 and 65536 pixels.");
        case Kind::Memory:
            return value.toInt() >= 8 && value.toInt() <= 1048576 ? QString{} : tr("Enter a whole number between 8 and 1048576 MiB.");
        case Kind::LatestType:
            return value == "release" || value == "any" ? QString{} : tr("Choose releases or any Minecraft version.");
        case Kind::Environment: {
            const auto env = value.toObject();
            if (!value.isObject() || env.size() > 256 || QJsonDocument(env).toJson(QJsonDocument::Compact).size() > 64 * 1024)
                return tr("Expected at most 256 environment variables in a 64 KiB object.");
            for (auto it = env.constBegin(); it != env.constEnd(); ++it) {
                const auto key = it.key();
                if (key.isEmpty() || key.contains(u'=') || key.contains(QChar::Null) || !singleLine(key) || !safeText(it.value()))
                    return tr("Environment variable names must be nonempty and values must be text.");
            }
            return {};
        }
        case Kind::Loaders: {
            if (!value.isArray() || value.toArray().size() > qsizetype(ModLoaderType::all().size()))
                return tr("Expected an array of supported mod loader IDs.");
            QSet<QString> seen;
            for (const auto& entry : value.toArray()) {
                const auto name = entry.toString();
                const auto type = ModLoaderType::fromString(name);
                if (!type.isValid() || type == ModLoaderType::DataPack || seen.contains(name))
                    return tr("Choose distinct supported mod loader IDs.");
                seen.insert(name);
            }
            return {};
        }
        default:
            break;
    }

    if (!safeText(value))
        return tr("Expected text of at most 64 KiB.");
    auto text = value.toString();
    if (kind == Kind::JavaArguments) {
        text.replace(QStringLiteral("\r\n"), QStringLiteral(" ")).replace(u'\r', u' ').replace(u'\n', u' ');
        value = text;
        return JavaCommon::jvmArgsError(text);
    }
    if (kind == Kind::Target || kind == Kind::World || kind == Kind::JavaPath) {
        if (!singleLine(text))
            return tr("Expected one line of text.");
        text = text.trimmed();
        value = text;
    }
    if (kind == Kind::World && (text == "." || text == ".." || text.contains(u'/') || text.contains(u'\\')))
        return tr("Choose a world folder by name.");
    if (kind == Kind::JavaPath && !text.isEmpty() && resolveJava(text).isEmpty())
        return tr("Choose an existing Java executable.");
    return {};
}

void orderMemory(QJsonObject& settings)
{
    const auto minimum = settings.value("MinMemAlloc").toInt();
    const auto maximum = settings.value("MaxMemAlloc").toInt();
    if (minimum > maximum) {
        settings.insert("MinMemAlloc", maximum);
        settings.insert("MaxMemAlloc", minimum);
    }
}

struct State {
    QJsonObject values;
    QJsonObject defaults;
    QJsonObject changes;
    QJsonArray loaders;
};

State loadState(MinecraftInstance* instance)
{
    State state;
    auto* settings = instance->settings();
    for (const auto& field : fields) {
        state.values.insert(field.key, toJson(field.kind, settings->get(field.key)));
        state.defaults.insert(field.key, toJson(field.kind, settings->getSetting(field.key)->defValue()));
    }
    state.values.insert("OverrideWindow", settings->get("OverrideWindow").toBool() || settings->get("OverrideMiscellaneous").toBool());

    auto* profile = instance->getPackProfile();
    profile->storedComponentVersion("net.minecraft");
    const auto detected = profile->getSupportedModLoaders();
    QJsonArray detectedLoaders;
    for (const auto loader : ModLoaderType::all()) {
        if (loader == ModLoaderType::DataPack)
            continue;
        state.loaders.append(QJsonObject{{"id", loader.toString()}, {"label", loader.displayName()}});
        if (detected.contains(loader))
            detectedLoaders.append(loader.toString());
    }
    state.defaults.insert("ModDownloadLoaders", detectedLoaders);
    if (!state.values.value("OverrideModDownloadLoaders").toBool())
        state.values.insert("ModDownloadLoaders", detectedLoaders);

    orderMemory(state.values);
    orderMemory(state.defaults);
    return state;
}

bool prepareChanges(State& state, const QJsonValue& changes, QString& error)
{
    if (changes.isUndefined())
        return true;
    if (!changes.isObject()) {
        error = tr("Expected an object of instance setting changes.");
        return false;
    }

    const auto requested = changes.toObject();
    for (auto it = requested.constBegin(); it != requested.constEnd(); ++it) {
        const auto* field = settingField(it.key());
        QJsonValue value = it.value();
        if (!field) {
            error = tr("Unknown instance setting %1.").arg(it.key());
            return false;
        }
        if (const auto reason = validate(field->kind, value); !reason.isEmpty()) {
            error = tr("%1: %2").arg(it.key(), reason);
            return false;
        }
        if (it.key() == "GlobalDataPacksPath" && !value.toString().isEmpty()) {
            const auto path = value.toString();
            const auto pieces = path.split('/');
            if (!singleLine(path) || !QDir::isRelativePath(path) || pieces.contains("..") || pieces.contains(".") ||
                pieces.contains(QString{})) {
                error = tr("Use a relative data pack path inside the game directory.");
                return false;
            }
        }
        state.changes.insert(it.key(), value);
    }

    const bool server = !state.changes.value("JoinServerOnLaunchAddress").toString().isEmpty();
    const bool world = !state.changes.value("JoinWorldOnLaunch").toString().isEmpty();
    if (server && world) {
        error = tr("Choose a server or a world for Quick Play.");
        return false;
    }
    if (server)
        state.changes.insert("JoinWorldOnLaunch", QString{});
    if (world)
        state.changes.insert("JoinServerOnLaunchAddress", QString{});

    for (auto it = state.changes.constBegin(); it != state.changes.constEnd(); ++it) {
        state.values.insert(it.key(), it.value());
    }
    for (const auto& field : fields) {
        if (field.gate && !state.values.value(field.gate).toBool())
            state.values.insert(field.key, state.defaults.value(field.key));
    }

    if (state.values.value("OverrideMemory").toBool() &&
        (state.changes.contains("MinMemAlloc") || state.changes.contains("MaxMemAlloc"))) {
        orderMemory(state.values);
        state.changes.insert("MinMemAlloc", state.values.value("MinMemAlloc"));
        state.changes.insert("MaxMemAlloc", state.values.value("MaxMemAlloc"));
    }
    return true;
}

void saveChanges(MinecraftInstance* instance, const State& state)
{
    auto* settings = instance->settings();
    const SettingsObject::Lock lock(settings);
    for (const auto& field : fields) {
        const auto value = state.changes.value(field.key);
        if (field.gate && !state.values.value(field.gate).toBool()) {
            if (state.changes.contains(field.gate))
                settings->reset(field.key);
            continue;
        }
        if (!value.isUndefined())
            settings->set(field.key, toSetting(field.kind, value));
    }
    if (state.changes.contains("OverrideWindow"))
        settings->set("OverrideMiscellaneous", state.values.value("OverrideWindow").toBool());
    if (state.changes.contains("JavaPath") && state.values.value("OverrideJavaLocation").toBool())
        settings->set("AutomaticJava", false);
}

}

QJsonObject instanceSettings(MinecraftInstance* instance, const QJsonObject& params, QString& error)
{
    if (!instance) {
        error = tr("Unknown instance.");
        return {};
    }
    auto state = loadState(instance);
    if (!prepareChanges(state, params.value("changes"), error))
        return {};
    if (!state.changes.isEmpty()) {
        saveChanges(instance, state);
        state = loadState(instance);
    }

    constexpr bool performance =
#ifdef Q_OS_LINUX
        true;
#else
        false;
#endif
    const auto capabilities = APPLICATION->capabilities();
    return {
        {"values", state.values},
        {"defaults", state.defaults},
        {"modLoaders", state.loaders},
        {"capabilities", QJsonObject{
            {"paneWindowManaged", true},
            {"accountSelection", false},
            {"performance", performance},
            {"gameMode", bool(capabilities & Application::SupportsGameMode)},
            {"mangoHud", bool(capabilities & Application::SupportsMangoHud)},
        }},
    };
}

void testInstanceJava(MinecraftInstance* instance, const QJsonObject& params, QObject* context,
                      std::function<void(QJsonObject, QString)> reply)
{
    if (!instance) {
        reply({}, tr("Unknown instance."));
        return;
    }
    auto state = loadState(instance);
    QString error;
    if (!prepareChanges(state, params.value("changes"), error)) {
        reply({}, error);
        return;
    }
    const auto path = resolveJava(state.values.value("JavaPath").toString());
    if (path.isEmpty()) {
        reply({}, tr("Select a Java executable before testing."));
        return;
    }
    if (JavaUtils::getJavaCheckPath().isEmpty()) {
        reply({}, tr("The Prism Java checker is missing from this installation."));
        return;
    }

    const auto args = state.values.value("JvmArgs").toString();
    if (const auto problem = JavaCommon::jvmArgsError(args); !problem.isEmpty()) {
        reply({}, problem);
        return;
    }
    auto* checker = new JavaChecker(path, args, state.values.value("MinMemAlloc").toInt(), state.values.value("MaxMemAlloc").toInt());
    checker->setParent(context);
    QObject::connect(checker, &Task::finished, checker, &QObject::deleteLater);
    QObject::connect(checker, &JavaChecker::checkFinished, context, [reply = std::move(reply)](const JavaChecker::Result& result) {
        const auto evidence = result.errorLog.left(4096).trimmed();
        if (result.validity != JavaChecker::Result::Validity::Valid) {
            const auto message = tr("The selected Java executable could not run with these settings.");
            reply({}, evidence.isEmpty() ? message : message + u'\n' + evidence);
            return;
        }
        reply({{"version", result.javaVersion.toString()}, {"architecture", result.realPlatform},
               {"vendor", result.javaVendor}, {"warnings", evidence}}, {});
    }, Qt::SingleShotConnection);
    checker->start();
}

}
