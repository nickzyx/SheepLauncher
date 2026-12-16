// SPDX-License-Identifier: GPL-3.0-only

#include <LocalPeer.h>
#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalServer>
#include <QLocalSocket>
#include <QLockFile>
#include <QRegularExpression>
#include <QResource>
#include <QTimer>
#include <QUrl>

#include <pthread.h>  // IWYU pragma: keep
#include <sys/stat.h>
#include <unistd.h>
#include <algorithm>
#include <array>
#include <csignal>  // IWYU pragma: keep
#include <cstdio>
#include <initializer_list>
#include <span>

#include "Accounts.h"
#include "Application.h"
#include "FileSystem.h"
#include "GlobalSettings.h"
#include "InstanceContent.h"
#include "InstanceIcons.h"
#include "InstanceList.h"
#include "InstanceVersions.h"
#include "LaunchSession.h"
#include "Library.h"
#include "MMCTime.h"
#include "PackCatalog.h"
#include "SkinLibrary.h"
#include "net/HttpMetaCache.h"
#include "settings/SettingsObject.h"
#include "tools/BaseProfiler.h"

namespace {
constexpr int g_protocolVersion = 1;
constexpr int g_maxRequest = 1024 * 1024;
// The console holds up to 8 MiB. Allow its base64 snapshot and the JSON envelope.
constexpr int g_maxConsoleRequest = 12 * 1024 * 1024;

constexpr int g_maxShortcut = 8192;
constexpr int g_maxOpen = 256 * 1024;
constexpr int g_openTimeout = 10000;

ApplicationId shortcutPeerId(const QDir& data)
{
    return ApplicationId::fromPathAndVersion(data.canonicalPath(), QStringLiteral("sheep-shortcut-v1"));
}

bool onlyFields(const QJsonObject& params, std::initializer_list<QStringView> fields)
{
    for (auto it = params.constBegin(); it != params.constEnd(); ++it) {
        if (std::ranges::find(fields, QStringView(it.key())) == fields.end()) {
            return false;
        }
    }
    return true;
}

bool validOpenText(const QJsonValue& value, qsizetype maxBytes)
{
    const auto text = value.toString();
    return !text.trimmed().isEmpty() && text.toUtf8().size() <= maxBytes &&
           std::ranges::none_of(text, [](QChar character) { return character.category() == QChar::Other_Control; });
}

bool validOpenUrl(const QJsonValue& value)
{
    if (!validOpenText(value, 8192)) {
        return false;
    }
    const QUrl url(value.toString());
    const auto scheme = url.scheme();
    return url.isValid() &&
           (scheme == "file" || scheme == "https" || scheme == "sheeplauncher" || scheme == "prismlauncher" || scheme == "modrinth");
}

bool validOpenRequest(const QJsonObject& params, bool legacyShortcut = false)
{
    const auto command = params.value("command").toString();
    if (command == "activate") {
        return params.size() == 1;
    }
    if (command == "import") {
        const auto urls = params.value("urls").toArray();
        return onlyFields(params, { u"command", u"urls" }) && !urls.isEmpty() && urls.size() <= 32 &&
               std::ranges::all_of(urls, validOpenUrl);
    }
    const bool shortcut = command == "shortcut" || legacyShortcut;
    if (!shortcut && command != "launch") {
        return false;
    }
    if (legacyShortcut && !onlyFields(params, { u"uuid", u"profile", u"world", u"server" })) {
        return false;
    }
    if (!legacyShortcut && shortcut && !onlyFields(params, { u"command", u"uuid", u"profile", u"world", u"server" })) {
        return false;
    }
    if (!shortcut && !onlyFields(params, { u"command", u"id", u"profile", u"world", u"server", u"offline" })) {
        return false;
    }

    static const QRegularExpression s_uuidPattern(QStringLiteral("\\A[0-9a-fA-F]{32}\\z"));
    static const QRegularExpression s_profilePattern(QStringLiteral("\\A[A-Za-z0-9_]{1,16}\\z"));
    static const QRegularExpression s_offlinePattern(QStringLiteral("\\A[A-Za-z0-9_]{3,16}\\z"));
    const auto field = [&params, legacyShortcut](QStringView key) {
        const auto value = params.value(key);
        return legacyShortcut && value.isNull() ? QJsonValue(QJsonValue::Undefined) : value;
    };
    const auto server = field(u"server");
    const auto world = field(u"world");
    const auto worldName = world.toString();
    if ((!server.isUndefined() && !validOpenText(server, 2048)) ||
        (!world.isUndefined() && (!server.isUndefined() || !validOpenText(world, 2048) || worldName == "." || worldName == ".." ||
                                  worldName.contains('/') || worldName.contains('\\')))) {
        return false;
    }
    const auto profile = field(u"profile");
    if (!profile.isUndefined() && !(shortcut ? s_uuidPattern : s_profilePattern).match(profile.toString()).hasMatch()) {
        return false;
    }
    if (shortcut) {
        return s_uuidPattern.match(params.value("uuid").toString()).hasMatch();
    }
    const auto offline = field(u"offline");
    return validOpenText(params.value("id"), 2048) && (offline.isUndefined() || s_offlinePattern.match(offline.toString()).hasMatch());
}

int forwardOpen(const QDir& data, const QByteArray& request, bool legacyShortcut)
{
    const auto maxSize = legacyShortcut ? g_maxShortcut : g_maxOpen;
    if (!data.isAbsolute() || data.canonicalPath().isEmpty() || request.size() > maxSize ||
        !validOpenRequest(QJsonDocument::fromJson(request).object(), legacyShortcut)) {
        return 2;
    }
    return LocalPeer::sendToServer(shortcutPeerId(data), request, legacyShortcut ? 3000 : g_openTimeout) ? 0 : 1;
}

// One frontend owns the process and all its launch sessions. The socket lives
// in a private, randomly named directory created by that frontend.
class Server final : public QObject {
   public:
    Server(const QDir& data, QObject* parent) : QObject(parent), m_accounts(data.filePath("accounts.json"))
    {
        // Keep external launches separate from the private RPC command channel.
        m_shortcutPeer = new LocalPeer(this, shortcutPeerId(data));
        m_shortcutPeer->setMessageHandler([this](const QByteArray& message) {
            if (!m_ready || m_closing || message.size() > g_maxOpen) {
                return false;
            }
            const auto params = QJsonDocument::fromJson(message).object();
            if (!params.contains("command")) {
                return message.size() <= g_maxShortcut && validOpenRequest(params, true) && sendOpen("shortcut.open", params);
            }
            return validOpenRequest(params) && sendOpen("launcher.open", params);
        });

        m_libraryChanged.setSingleShot(true);
        connect(&m_libraryChanged, &QTimer::timeout, this, [this] { send({ { "method", "instances.changed" } }); });
        const auto scheduleLibraryChanged = [this] {
            // Wait until the model has finished updating all affected rows.
            if (m_ready && !m_closing && !m_libraryChanged.isActive()) {
                m_libraryChanged.start(0);
            }
        };
        const auto* instances = APPLICATION->instances();
        connect(instances, &InstanceList::rowsInserted, this, scheduleLibraryChanged);
        connect(instances, &InstanceList::rowsRemoved, this, scheduleLibraryChanged);
    }

    bool listen(const QString& path)
    {
        m_listener.setSocketOptions(QLocalServer::UserAccessOption);
        connect(&m_listener, &QLocalServer::newConnection, this, [this] {
            m_peer = m_listener.nextPendingConnection();
            m_listener.close();
            m_peer->setReadBufferSize(g_maxConsoleRequest + 1);
            connect(m_peer, &QLocalSocket::readyRead, this, &Server::readRequests);
            connect(m_peer, &QLocalSocket::disconnected, this, [this] {
                m_closing = true;
                m_accounts.disconnectFrontend();
                m_library.prompts.disconnectFrontend();
                for (auto* session : m_sessions.values()) {
                    session->frontendDisconnected();
                }
                quitIfIdle();
            });
            readRequests();
        });
        QTimer::singleShot(15000, this, [this] {
            if (!m_ready) {
                QCoreApplication::exit(1);
            }
        });
        if (!m_listener.listen(path)) {
            qCritical() << m_listener.errorString();
            return false;
        }
        return true;
    }

   private:
    void quitIfIdle()
    {
        if (m_closing && m_sessions.isEmpty() && !m_library.staging() && !m_library.catalog.managingJava()) {
            QCoreApplication::quit();
        }
    }

    bool send(QJsonObject message)
    {
        if (m_closing || !m_peer || m_peer->state() != QLocalSocket::ConnectedState) {
            return false;
        }
        message.insert("jsonrpc", "2.0");
        const auto bytes = QJsonDocument(message).toJson(QJsonDocument::Compact) + '\n';
        return m_peer->write(bytes) == bytes.size();
    }

    bool sendOpen(const QString& method, const QJsonObject& params)
    {
        if (!send({ { "method", method }, { "params", params } })) {
            return false;
        }
        m_peer->flush();
        return !m_closing && m_peer->state() == QLocalSocket::ConnectedState;
    }

    void error(QJsonValue id, int code, const QString& message)
    {
        send({ { "id", id }, { "error", QJsonObject{ { "code", code }, { "message", message } } } });
    }

    void readRequests()
    {
        while (!m_closing && m_peer->canReadLine()) {
            QJsonParseError parse;
            const auto line = m_peer->readLine();
            const auto doc = QJsonDocument::fromJson(line, &parse);
            if (parse.error != QJsonParseError::NoError) {
                error(QJsonValue::Null, -32700, "Invalid JSON");
            } else {
                const auto object = doc.object();
                const auto method = object.value("method").toString();
                if (line.size() > g_maxRequest && !((method == "instances.content.uploadOptions" || method == "instances.content.upload") &&
                                                    object.value("params").toObject().value("section") == "console")) {
                    error(object.value("id"), -32602, "Request exceeds the size limit");
                    continue;
                }
                dispatch(object);
            }
        }
        if (m_peer->bytesAvailable() > g_maxConsoleRequest) {
            m_peer->abort();
        }
    }

    void dispatch(const QJsonObject& request)
    {
        auto id = request.value("id");
        const auto method = request.value("method").toString();
        const auto params = request.value("params").toObject();
        if (request.value("jsonrpc") != "2.0" || method.isEmpty() || (!id.isString() && !id.isDouble())) {
            error(QJsonValue::Null, -32600, "Invalid JSON-RPC request");
            return;
        }
        if (request.contains("params") && !request.value("params").isObject()) {
            error(id, -32602, "Expected an object for params");
            return;
        }

        const auto reply = [this, id](QJsonObject result, const QString& failure) {
            quitIfIdle();
            if (!failure.isEmpty()) {
                error(id, -32005, failure);
                return;
            }
            send({ { "id", id }, { "result", result } });
        };
        QJsonObject result;
        if (method == "hello") {
            if (params.value("version").toInt() != g_protocolVersion) {
                error(id, -32001, "Unsupported Sheep protocol version");
                return;
            }
            if (!m_ready) {
                m_shortcutPeer->isClient();
            }
            m_ready = true;
            result.insert("version", g_protocolVersion);
        } else if (!m_ready) {
            error(id, -32001, "Send hello first");
            return;
        } else if (method == "accounts.list" || method == "accounts.login" || method == "accounts.cancel" || method == "accounts.select" ||
                   method == "accounts.remove" || method == "accounts.refresh" || method == "accounts.cape" || method == "accounts.move" ||
                   method == "accounts.addOffline") {
            if (!m_accounts.loadError().isEmpty()) {
                error(id, -32005, m_accounts.loadError());
                return;
            }
            if (method == "accounts.cape") {
                const auto accountId = params.value("accountId").toString();
                const auto capeId = params.value("capeId").toString();
                if (accountId.isEmpty() || accountId.size() > 32 || capeId.isEmpty() || capeId.size() > 64) {
                    error(id, -32602, "Specify an account ID and cape ID");
                    return;
                }
                m_accounts.cape(accountId, capeId, reply);
                return;
            }
            if (method == "accounts.login" || method == "accounts.cancel") {
                const auto value = params.value("loginId");
                const auto key = value.toString();
                if (!value.isString() || key.trimmed().isEmpty() || key.size() > 128) {
                    error(id, -32602, "Specify a nonempty login ID of at most 128 characters");
                    return;
                }
                const auto account = params.value("accountId");
                if (method == "accounts.login" && !account.isUndefined() && (!account.isString() || account.toString().size() != 32)) {
                    error(id, -32602, "Specify the saved Microsoft account ID");
                    return;
                }
                const auto flow = params.value("flow").toString();
                if (method == "accounts.login" && params.contains("flow") && flow != "device" && flow != "browser") {
                    error(id, -32602, "Specify either device or browser sign-in");
                    return;
                }
                const auto failure = method == "accounts.login" ? m_accounts.login(key, account.toString().toLower(), flow != "browser")
                                                                : m_accounts.cancel(key);
                if (!failure.isEmpty()) {
                    error(id, -32005, failure);
                    return;
                }
            } else if (method == "accounts.addOffline") {
                const auto failure = m_accounts.addOffline(params.value("name").toString());
                if (!failure.isEmpty()) {
                    error(id, -32005, failure);
                    return;
                }
            } else if (method == "accounts.move") {
                const auto source = params.value("accountId").toString();
                const auto target = params.value("targetId").toString();
                if (source.size() != 32 || target.size() != 32) {
                    error(id, -32602, "Specify two saved account IDs");
                    return;
                }
                const auto failure = m_accounts.move(source, target);
                if (!failure.isEmpty()) {
                    error(id, -32005, failure);
                    return;
                }
            } else if (method == "accounts.select" || method == "accounts.remove" || method == "accounts.refresh") {
                const auto value = params.value("accountId");
                if (!value.isString() || (method != "accounts.select" && value.toString().isEmpty())) {
                    error(id, -32602, "Specify an account ID");
                    return;
                }
                const auto key = value.toString();
                if (method == "accounts.refresh") {
                    m_accounts.refresh(key, reply);
                    return;
                }
                const auto demo = params.value("demo");
                if (method == "accounts.select" && !demo.isUndefined() && (!demo.isBool() || (demo.toBool() && !key.isEmpty()))) {
                    error(id, -32602, "Demo mode requires an empty account ID");
                    return;
                }
                const auto failure = method == "accounts.select" ? m_accounts.select(key, demo.toBool()) : m_accounts.remove(key);
                if (!failure.isEmpty()) {
                    error(id, -32005, failure);
                    return;
                }
            }
            result = m_accounts.snapshot();
        } else if (method == "accounts.skin.apply" || method == "accounts.skin.reset") {
            if (!m_accounts.loadError().isEmpty()) {
                error(id, -32005, m_accounts.loadError());
                return;
            }
            m_accounts.changeSkin(params, method == "accounts.skin.reset", reply);
            return;
        } else if (method == "skins.download") {
            Sheep::downloadSkin(this, params, reply);
            return;
        } else if (method == "skins.list" || method == "skins.import" || method == "skins.export" || method == "skins.rename" ||
                   method == "skins.delete") {
            QString failure;
            const auto skins = Sheep::skinLibrary(method, params, failure);
            reply(skins, failure);
            return;
        } else if (method == "metadata.clear") {
            if (!m_active.isEmpty() || m_library.staging() || m_library.catalog.managingJava()) {
                reply({}, tr("Finish active games, launches and installations before clearing metadata."));
            } else if (!APPLICATION->metacache()->clearMetadata()) {
                reply({}, tr("Could not clear metadata. Close Sheep and check the meta folder and metacache file permissions."));
            } else {
                reply({}, {});
            }
            return;
        } else if (method == "settings.get") {
            reply(Sheep::globalSettings(), {});
            return;
        } else if (method == "settings.update") {
            if (!params.value("changes").isObject()) {
                error(id, -32602, "Expected a changes object");
                return;
            }
            const auto changes = params.value("changes").toObject();
            const auto failure =
                Sheep::updateGlobalSettings(changes, !m_active.isEmpty() || m_library.staging() || m_library.catalog.managingJava());
            reply(failure.isEmpty() ? Sheep::globalSettings(changes.contains("PinnedJavaPaths")) : QJsonObject{}, failure);
            return;
        } else if (method == "settings.profiler.check") {
            const auto key = params.value("profiler").toString();
            const auto path = params.value("path");
            const auto browse = params.value("browse");
            if ((key != "jprofiler" && key != "jvisualvm") || !path.isString() || !browse.isBool() ||
                path.toString().contains(QChar::Null)) {
                error(id, -32602, "Invalid profiler check");
                return;
            }
            const auto factory = APPLICATION->profilers().value(key);
            if (!factory) {
                error(id, -32005, "This profiler is unavailable.");
                return;
            }
            const auto candidate = browse.toBool() ? FS::NormalizePath(path.toString()) : path.toString();
            QString failure;
            if (!factory->check(candidate, &failure)) {
                error(id, -32005, failure);
                return;
            }
            result.insert("path", candidate);
        } else if (method == "settings.java.test") {
            m_library.catalog.testJava(params, reply);
            return;
        } else if (method == "settings.java.detect" || method == "settings.java.installed") {
            m_library.catalog.detectJava(method.endsWith("installed"), reply);
            return;
        } else if (method == "settings.java.pinnable") {
            m_library.catalog.pinnableJava(reply);
            return;
        } else if (method == "settings.java.catalog") {
            m_library.catalog.javaCatalog(params, nullptr, reply);
            return;
        } else if (method == "settings.java.downloads") {
            m_library.catalog.javaDownloads(params, reply);
            return;
        } else if (method == "settings.java.download.cancel") {
            m_library.catalog.cancelJavaDownload(params.value("operationId").toString(), reply);
            return;
        } else if (method == "settings.java.download" || method == "settings.java.remove") {
            if (!m_active.isEmpty() || m_library.catalog.managingJava()) {
                error(id, -32002, "Finish active Java operations and stop instances first");
                return;
            }
            if (method == "settings.java.remove") {
                m_library.catalog.removeJava(params.value("id").toString(), reply);
                return;
            }
            m_library.catalog.downloadJava(params, reply);
            return;
        } else if (method == "instances.list") {
            m_libraryChanged.stop();
            auto* const settings = APPLICATION->settings();
            const bool withoutDays = settings->get("ShowGameTimeWithoutDays").toBool();
            const auto customIcons = Sheep::customInstanceIcons();
            result.insert("instances", Sheep::Library::instances(withoutDays, customIcons));
            result.insert("groups", Sheep::Library::groups());
            result.insert("groupIcons", Sheep::Library::groupIcons());
            result.insert("canUndoTrash", APPLICATION->instances()->trashedSomething());
            if (settings->get("ShowGlobalGameTime").toBool()) {
                const auto seconds = APPLICATION->instances()->getTotalPlayTime();
                if (seconds > 0) {
                    result.insert("globalPlaytime", Time::prettifyDuration(seconds, withoutDays));
                }
            }
            result.insert("modsDirectory", QDir(settings->get("CentralModsDir").toString()).absolutePath());
            result.insert("skinsDirectory", QDir(settings->get("SkinsDir").toString()).absolutePath());
            result.insert("showModIssues", settings->get("ShowModIncompat").toBool() && !settings->get("ModMetadataDisabled").toBool());
            result.insert("refreshAfterLaunch", settings->get("InstSortMode").toString() == "LastLaunch");
            result.insert("customIcons", customIcons);
        } else if (method == "instances.icons.list" || method == "instances.icons.import" || method == "instances.icons.remove") {
            QString failure;
            const auto icons = Sheep::instanceIcons(method, params, failure);
            reply(icons, failure);
            return;
        } else if (method == "instances.undoTrash") {
            auto* instances = APPLICATION->instances();
            if (!instances->trashedSomething()) {
                error(id, -32002, "No instance is available to restore.");
                return;
            }
            if (m_library.staging()) {
                error(id, -32002, "Wait for the current instance operation to finish.");
                return;
            }
            const bool restored = instances->undoTrashInstance();
            instances->loadList();
            result.insert("restored", restored);
        } else if (method == "instances.resourceTarget") {
            QString failure;
            const auto target = Sheep::instanceResourceTarget(params, failure);
            reply(target, failure);
            return;
        } else if (method == "instances.details") {
            QString failure;
            const auto details = Sheep::Library::details(params.value("instanceId").toString(), failure);
            reply(details, failure);
            return;
        } else if (method == "instances.shortcutOptions" || method == "instances.shortcut") {
            const auto instanceId = params.value("instanceId").toString();
            if (m_active.contains(instanceId)) {
                error(id, -32002, "Stop the instance before creating a shortcut");
                return;
            }
            if (method == "instances.shortcut" && params.contains("profileId") && !m_accounts.loadError().isEmpty()) {
                error(id, -32005, m_accounts.loadError());
                return;
            }
            QString failure;
            const auto shortcut = method == "instances.shortcutOptions" ? Sheep::Library::shortcutOptions(instanceId, failure)
                                                                        : Sheep::Library::shortcut(instanceId, params, failure);
            reply(shortcut, failure);
            return;
        } else if (method == "instances.settings" || method == "instances.settings.update" || method == "instances.content" ||
                   method == "instances.content.update" || method == "instances.servers.status" ||
                   method == "instances.content.uploadOptions" || method == "instances.content.upload" || method == "instances.downloads" ||
                   method == "instances.downloads.update" || method == "instances.versions" || method == "instances.versions.update" ||
                   method == "instances.versions.catalog" || method == "instances.versions.openFolder" ||
                   method == "instances.versions.downloadAll" || method == "instances.versions.downloadStatus" ||
                   method == "instances.versions.cancelDownload" || method == "instances.java.catalog" || method == "java.test") {
            if ((method.endsWith(".update") || method == "instances.versions.downloadAll") &&
                m_active.contains(params.value("instanceId").toString())) {
                error(id, -32002, "Stop the instance before editing it");
                return;
            }
            if (method == "instances.versions.downloadAll" && !m_accounts.loadError().isEmpty()) {
                error(id, -32005, m_accounts.loadError());
                return;
            }
            if (params.value("section") == "console" && !m_active.contains(params.value("instanceId").toString())) {
                error(id, -32002, "The console session has ended.");
                return;
            }
            m_library.editor(method, params, reply);
            return;
        } else if (method == "versions.list") {
            if (params.contains("refresh") && !params.value("refresh").isBool()) {
                error(id, -32602, "Specify a boolean refresh value");
                return;
            }
            const bool loaders = params.value("includeLoaders").toBool();
            m_library.catalog.versions(
                [loaders, reply](QJsonObject result, const QString& error) {
                    if (loaders && error.isEmpty()) {
                        result.insert("loaders", Sheep::installableLoaders());
                    }
                    reply(result, error);
                },
                params.value("refresh").toBool());
            return;
        } else if (method == "versions.loader") {
            Sheep::loadLoaderVersions(params, reply);
            return;
        } else if (method == "packs.filterOptions") {
            if (params.value("provider").toString() != "modrinth") {
                error(id, -32602, "Choose Modrinth for modpack filters.");
                return;
            }
            Sheep::modrinthFilterOptions(this, reply);
            return;
        } else if (method == "packs.setDisclosureFilter") {
            reply({}, Sheep::saveModrinthExclusions(params.value("excludeDisclosureTypes")));
            return;
        } else if (method == "packs.catalog") {
            m_library.packs(params, reply);
            return;
        } else if (method == "packs.logo") {
            m_library.packLogo(params.value("logoKey").toString(), reply);
            return;
        } else if (method == "java.list") {
            Sheep::RuntimeCatalog::javaList(reply);
            return;
        } else if (method == "java.select") {
            if (!params.value("path").isString()) {
                error(id, -32602, "Specify a Java path or an empty string for automatic selection");
                return;
            }
            if (!m_sessions.isEmpty()) {
                error(id, -32002, "Stop active instances before changing Java");
                return;
            }
            m_library.catalog.selectJava(params.value("path").toString(), reply, params.value("preserveAutomatic").toBool());
            return;
        } else if (method == "instances.modpack.preview" || method == "instances.modpack.update" ||
                   method == "instances.modpack.versions" || method == "instances.modpack.apply") {
            if (m_active.contains(params.value("instanceId").toString())) {
                error(id, -32002, "Stop the instance before updating its modpack");
                return;
            }
#ifdef Q_OS_MACOS
            m_library.managedPack(method, params, reply);
#else
            reply({}, QObject::tr("Managed modpack updates are unavailable on this platform."));
#endif
            return;
        } else if (method == "packs.prompt") {
            result = m_library.prompts.state();
        } else if (method == "packs.respond") {
            reply({}, m_library.prompts.respond(params));
            return;
        } else if (method == "instances.template") {
            result.insert("revision", Sheep::Library::templateRevision());
        } else if (method == "instances.creationRoots") {
            result = Sheep::Library::creationRoots();
        } else if (method == "instances.ftbAppList") {
            m_library.ftbAppList(params, reply);
            return;
        } else if (method == "instances.importStatus" || method == "instances.cancelImport") {
            result = m_library.archiveOperation(params.value("operationId").toString(), method == "instances.cancelImport");
        } else if (method == "instances.create" || method == "instances.import") {
            m_library.create(params, method == "instances.import", reply);
            return;
        } else if (method == "instances.export") {
            const auto instanceId = params.value("instanceId").toString();
            if (m_active.contains(instanceId)) {
                error(id, -32002, "Stop the instance before exporting it");
                return;
            }
            m_library.exportArchive(instanceId, params, reply);
            return;
        } else if (method == "groups.create" || method == "groups.rename" || method == "groups.remove" || method == "groups.icon") {
            reply({}, m_library.editGroup(params, method));
            return;
        } else if (method == "instances.notes") {
            const auto instanceId = params.value("instanceId").toString();
            if (m_active.contains(instanceId)) {
                error(id, -32002, "Stop the instance before editing it");
                return;
            }
            QString failure;
            const auto saved = Sheep::Library::saveNotes(instanceId, params, failure);
            reply(saved, failure);
            return;
        } else if (method == "instances.copy" || method == "instances.rename" || method == "instances.group" ||
                   method == "instances.remove" || method == "instances.memory" || method == "instances.icon") {
            const auto instanceId = params.value("instanceId").toString();
            if (m_active.contains(instanceId)) {
                error(id, -32002, "Stop the instance before editing it");
                return;
            }
            if (method == "instances.copy") {
                m_library.copy(instanceId, params, reply);
                return;
            }
            if (method == "instances.rename") {
                QString failure;
                const auto renamed = m_library.rename(instanceId, params, failure);
                reply(renamed, failure);
                return;
            }
            if (method == "instances.remove") {
                QString failure;
                const auto removed = m_library.remove(instanceId, params, failure);
                reply(removed, failure);
                return;
            }
            reply({}, Sheep::Library::edit(instanceId, params, method));
            return;
        } else if (method == "instances.profiler") {
            const auto instanceId = params.value("instanceId").toString();
            auto* instance = APPLICATION->instances()->getInstanceById(instanceId);
            if (!instance || instance->id() != instanceId || instance->uuid() != params.value("instanceUuid").toString()) {
                error(id, -32602, "The requested instance has changed.");
                return;
            }
            const auto choice = params.value("profiler");
            if (!choice.isUndefined()) {
                const auto key = choice.toString();
                if (!choice.isString() || (!key.isEmpty() && key != "jprofiler" && key != "jvisualvm")) {
                    error(id, -32602, "Invalid profiler choice.");
                    return;
                }
                if (m_active.contains(instanceId) || !instance->canLaunch()) {
                    error(id, -32002, "Stop the instance before changing its profiler.");
                    return;
                }
                QString failure;
                const auto lock = Sheep::Library::lockInstance(instanceId, failure);
                if (!lock) {
                    reply({}, failure);
                    return;
                }
                if (!key.isEmpty()) {
                    const auto profiler = APPLICATION->profilers().value(key);
                    if (!profiler || !profiler->checkForLaunch(&failure)) {
                        reply({}, failure.isEmpty() ? QString("This profiler is unavailable.") : failure);
                        return;
                    }
                }
                instance->settings()->set("Profiler", key);
            }
            result.insert("selected", instance->settings()->get("Profiler").toString());
            for (const auto& key : { QStringLiteral("jprofiler"), QStringLiteral("jvisualvm") }) {
                QString failure;
                const auto profiler = APPLICATION->profilers().value(key);
                result.insert(key, profiler && profiler->checkForLaunch(&failure));
            }
        } else if (method == "launch.start") {
            if (!m_accounts.loadError().isEmpty()) {
                error(id, -32005, m_accounts.loadError());
                return;
            }
            const auto key = params.value("launchId").toString();
            const auto instanceId = params.value("instanceId").toString();
            auto* instance = APPLICATION->instances()->getInstanceById(instanceId);
            if (key.isEmpty() || key.size() > 128 || !instance || instance->id() != instanceId) {
                error(id, -32602, "Invalid launch ID or unknown instance");
                return;
            }
            if (params.contains("instanceUuid") && params.value("instanceUuid").toString() != instance->uuid()) {
                error(id, -32002, "The instance associated with this shortcut has changed");
                return;
            }
            if (m_sessions.contains(key) || m_active.contains(instanceId) || instance->isRunning()) {
                error(id, -32002, "Launch ID or instance already active");
                return;
            }

            QString lockError;
            auto lock = Sheep::Library::lockInstance(instanceId, lockError);
            if (!lock) {
                error(id, -32002, lockError);
                return;
            }
            m_launchLocks[instanceId] = std::move(lock);

            auto* session = new Sheep::LaunchSession(instance, m_accounts, params, this);
            m_sessions.insert(key, session);
            m_active.insert(instanceId);
            connect(session, &Sheep::LaunchSession::launchEvent, this, [this, key](QJsonObject event) {
                event.insert("launchId", key);
                send({ { "method", "launch.event" }, { "params", event } });
            });
            connect(session, &Sheep::LaunchSession::finished, this, [this, session, key, instanceId] {
                m_sessions.remove(key);
                m_active.remove(instanceId);
                m_launchLocks.remove(instanceId);
                session->deleteLater();
                quitIfIdle();
            });
            if (const auto failure = session->start(); !failure.isEmpty()) {
                m_sessions.remove(key);
                m_active.remove(instanceId);
                m_launchLocks.remove(instanceId);
                session->deleteLater();
                error(id, -32003, failure);
                return;
            }
            result.insert("launchId", key);
            if (params.value("rememberAccount").toBool()) {
                result.insert("accountDefaultChanged", true);
            }
        } else if (method == "launch.cancel" || method == "launch.respond") {
            auto* session = m_sessions.value(params.value("launchId").toString());
            if (!session) {
                error(id, -32602, "Unknown launch ID");
                return;
            }
            if (method == "launch.cancel") {
                if (!session->cancel()) {
                    error(id, -32004, "Unable to cancel this launch");
                    return;
                }
            } else if (!session->respond(params.value("promptId").toString(), params.value("response"))) {
                error(id, -32602, "Invalid prompt or response");
                return;
            }
        } else {
            error(id, -32601, "Unknown method");
            return;
        }
        send({ { "id", id }, { "result", result } });
    }

    QLocalServer m_listener;
    Sheep::Accounts m_accounts;
    Sheep::Library m_library;
    QTimer m_libraryChanged;
    QLocalSocket* m_peer = nullptr;
    QHash<QString, Sheep::LaunchSession*> m_sessions;
    QSet<QString> m_active;
    QHash<QString, std::shared_ptr<Sheep::InstanceLock>> m_launchLocks;
    LocalPeer* m_shortcutPeer;
    bool m_ready = false;
    bool m_closing = false;
};
}  // namespace

int main(int argc, char** argv)
{
    // GPUI spawns us from a dispatch worker. Its blocked signal mask survives
    // exec, but Qt needs SIGCHLD to reap JavaCheck and the game processes.
    sigset_t signalsToUnblock{};
    sigemptyset(&signalsToUnblock);
    sigaddset(&signalsToUnblock, SIGCHLD);
    pthread_sigmask(SIG_UNBLOCK, &signalsToUnblock, nullptr);

    const std::span<char*> args(argv, static_cast<std::size_t>(argc));
    if (argc == 3 && QByteArray(args[1]) == "--forward-open") {
        const QCoreApplication core(argc, argv);
        QFile input;
        if (!input.open(stdin, QIODevice::ReadOnly)) {
            return 2;
        }
        QByteArray request;
        std::array<char, 4096> buffer{};
        while (request.size() <= g_maxOpen) {
            const auto count = input.read(buffer.data(), std::min<qint64>(buffer.size(), g_maxOpen + 1 - request.size()));
            if (count < 0) {
                return 2;
            }
            if (count == 0) {
                break;
            }
            request.append(buffer.data(), count);
        }
        return forwardOpen(QDir(QFile::decodeName(args[2])), request, false);
    }
    if (argc == 5 && QByteArray(args[1]) == "--forward-shortcut" && QByteArray(args[3]) == "--request") {
        const QDir data(QFile::decodeName(args[2]));
        const QByteArray request(args[4]);
        const QCoreApplication core(argc, argv);
        return forwardOpen(data, request, true);
    }

    if (argc != 5 || QByteArray(args[1]) != "--socket" || QByteArray(args[3]) != "--data") {
        qCritical("Usage: sheep-backend --socket /private/directory/rpc --data /absolute/data/root");
        return 2;
    }
    const QFileInfo socket(QFile::decodeName(args[2]));
    const QDir data(QFile::decodeName(args[4]));
    struct stat info = {};
    if (!socket.isAbsolute() || ::lstat(QFile::encodeName(socket.absolutePath()).constData(), &info) != 0 || !S_ISDIR(info.st_mode) ||
        info.st_uid != ::geteuid() || ((info.st_mode & 0077U) != 0)) {
        qCritical("The socket requires a private directory owned by the current user.");
        return 2;
    }
    ::umask(0077);
    if (!data.isAbsolute() || !data.mkpath(".") || data.exists("prismlauncher.cfg") || data.exists("multimc.cfg") ||
        data.exists("polymc.cfg") || QFileInfo(data.filePath("instances")).isSymLink()) {
        qCritical("An isolated SheepLauncher data directory is required.");
        return 2;
    }
    QLockFile lock(data.filePath(".sheep.lock"));
    lock.setStaleLockTime(0);
    if (!lock.tryLock()) {
        qCritical("Cannot lock the SheepLauncher data directory. Another backend may be running.");
        return 1;
    }

    // Only the GPUI process should own desktop windows, menus and Dock integration.
    qputenv("QT_QPA_PLATFORM", "offscreen");
    auto dirOption = std::to_array("--dir");
    std::array<char*, 4> appArgs{ args[0], dirOption.data(), args[4], nullptr };
    int appArgc = 3;
    Application app(appArgc, appArgs.data(), Application::Mode::Backend);
    if (app.status() != Application::Initialized) {
        return 1;
    }
    Server server(data, &app);
    if (!server.listen(socket.absoluteFilePath())) {
        return 1;
    }
    return Application::exec();
}
