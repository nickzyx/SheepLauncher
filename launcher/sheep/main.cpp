// SPDX-License-Identifier: GPL-3.0-only

#include <LocalPeer.h>
#include <QCoreApplication>
#include <QDir>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLocalServer>
#include <QLocalSocket>
#include <QLockFile>
#include <QTimer>
#include <QResource>

#include <pthread.h>
#include <signal.h>
#include <sys/stat.h>
#include <unistd.h>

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
#include "SkinLibrary.h"
#include "settings/SettingsObject.h"
#include "tools/BaseProfiler.h"

namespace {
constexpr int protocolVersion = 1;
constexpr int maxRequest = 1024 * 1024;

constexpr int maxShortcut = 8192;

ApplicationId shortcutPeerId(const QDir& data)
{
    return ApplicationId::fromPathAndVersion(data.canonicalPath(), QStringLiteral("sheep-shortcut-v1"));
}

// One frontend owns the process and all its launch sessions. The socket lives
// in a private, randomly named directory created by that frontend.
class Server final : public QObject {
   public:
    explicit Server(const QDir& data) : accounts(data.filePath("accounts.json"))
    {
        // Keep external launches separate from the private RPC command channel.
        auto* shortcuts = new LocalPeer(this, shortcutPeerId(data));
        connect(shortcuts, &LocalPeer::messageReceived, this, [this](const QByteArray& message) {
            if (!ready || closing || message.size() > maxShortcut)
                return;
            const auto params = QJsonDocument::fromJson(message).object();
            if (!params.isEmpty())
                send({ { "method", "shortcut.open" }, { "params", params } });
        });
        shortcutPeer = shortcuts;
    }

    bool listen(const QString& path)
    {
        listener.setSocketOptions(QLocalServer::UserAccessOption);
        connect(&listener, &QLocalServer::newConnection, this, [this] {
            peer = listener.nextPendingConnection();
            listener.close();
            peer->setReadBufferSize(maxRequest + 1);
            connect(peer, &QLocalSocket::readyRead, this, &Server::readRequests);
            connect(peer, &QLocalSocket::disconnected, this, [this] {
                closing = true;
                accounts.disconnectFrontend();
                for (auto* session : sessions.values())
                    session->frontendDisconnected();
                quitIfIdle();
            });
            readRequests();
        });
        QTimer::singleShot(15000, this, [this] {
            if (!ready)
                QCoreApplication::exit(1);
        });
        if (!listener.listen(path)) {
            qCritical() << listener.errorString();
            return false;
        }
        return true;
    }

   private:
    void quitIfIdle()
    {
        if (closing && sessions.isEmpty() && !library.staging() && !library.catalog.managingJava())
            QCoreApplication::quit();
    }

    void send(QJsonObject message)
    {
        if (closing)
            return;
        message.insert("jsonrpc", "2.0");
        peer->write(QJsonDocument(message).toJson(QJsonDocument::Compact) + '\n');
    }

    void error(QJsonValue id, int code, const QString& message)
    {
        send({ { "id", id }, { "error", QJsonObject{ { "code", code }, { "message", message } } } });
    }

    void readRequests()
    {
        while (!closing && peer->canReadLine()) {
            QJsonParseError parse;
            auto doc = QJsonDocument::fromJson(peer->readLine(), &parse);
            if (parse.error != QJsonParseError::NoError)
                error(QJsonValue::Null, -32700, "Invalid JSON");
            else
                dispatch(doc.object());
        }
        if (peer->bytesAvailable() > maxRequest)
            peer->abort();
    }

    void dispatch(const QJsonObject& request)
    {
        auto id = request.value("id");
        auto method = request.value("method").toString();
        auto params = request.value("params").toObject();
        if (request.value("jsonrpc") != "2.0" || method.isEmpty() || (!id.isString() && !id.isDouble()))
            return error(QJsonValue::Null, -32600, "Invalid JSON-RPC request");
        if (request.contains("params") && !request.value("params").isObject())
            return error(id, -32602, "Expected an object for params");

        const auto reply = [this, id](QJsonObject result, const QString& failure) {
            quitIfIdle();
            if (!failure.isEmpty())
                return error(id, -32005, failure);
            send({ { "id", id }, { "result", result } });
        };
        QJsonObject result;
        if (method == "hello") {
            if (params.value("version").toInt() != protocolVersion)
                return error(id, -32001, "Unsupported Sheep protocol version");
            if (!ready)
                shortcutPeer->isClient();
            ready = true;
            result.insert("version", protocolVersion);
        } else if (!ready) {
            return error(id, -32001, "Send hello first");
        } else if (method == "accounts.list" || method == "accounts.login" || method == "accounts.cancel" || method == "accounts.select" ||
                   method == "accounts.remove" || method == "accounts.refresh" || method == "accounts.cape" || method == "accounts.move") {
            if (!accounts.loadError().isEmpty())
                return error(id, -32005, accounts.loadError());
            if (method == "accounts.cape") {
                const auto accountId = params.value("accountId").toString();
                const auto capeId = params.value("capeId").toString();
                if (accountId.isEmpty() || accountId.size() > 32 || capeId.isEmpty() || capeId.size() > 64)
                    return error(id, -32602, "Specify an account ID and cape ID");
                return accounts.cape(accountId, capeId, reply);
            } else if (method == "accounts.login" || method == "accounts.cancel") {
                const auto value = params.value("loginId");
                const auto key = value.toString();
                if (!value.isString() || key.trimmed().isEmpty() || key.size() > 128)
                    return error(id, -32602, "Specify a nonempty login ID of at most 128 characters");
                const auto failure = method == "accounts.login" ? accounts.login(key) : accounts.cancel(key);
                if (!failure.isEmpty())
                    return error(id, -32005, failure);
            } else if (method == "accounts.move") {
                const auto source = params.value("accountId").toString();
                const auto target = params.value("targetId").toString();
                if (source.size() != 32 || target.size() != 32)
                    return error(id, -32602, "Specify two saved account IDs");
                const auto failure = accounts.move(source, target);
                if (!failure.isEmpty())
                    return error(id, -32005, failure);
            } else if (method == "accounts.select" || method == "accounts.remove" || method == "accounts.refresh") {
                const auto value = params.value("accountId");
                if (!value.isString() || (method != "accounts.select" && value.toString().isEmpty()))
                    return error(id, -32602, "Specify an account ID");
                const auto key = value.toString();
                if (method == "accounts.refresh")
                    return accounts.refresh(key, reply);
                const auto demo = params.value("demo");
                if (method == "accounts.select" && !demo.isUndefined() && (!demo.isBool() || (demo.toBool() && !key.isEmpty())))
                    return error(id, -32602, "Demo mode requires an empty account ID");
                const auto failure = method == "accounts.select" ? accounts.select(key, demo.toBool()) : accounts.remove(key);
                if (!failure.isEmpty())
                    return error(id, -32005, failure);
            }
            result = accounts.snapshot();
        } else if (method == "skins.list" || method == "skins.import" || method == "skins.export") {
            QString failure;
            const auto skins = Sheep::skinLibrary(method, params, failure);
            return reply(skins, failure);
        } else if (method == "settings.get") {
            return reply(Sheep::globalSettings(), {});
        } else if (method == "settings.update") {
            if (!params.value("changes").isObject())
                return error(id, -32602, "Expected a changes object");
            const auto changes = params.value("changes").toObject();
            const auto failure =
                Sheep::updateGlobalSettings(changes, !active.isEmpty() || library.staging() || library.catalog.managingJava());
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
            return library.catalog.testJava(params, reply);
        } else if (method == "settings.java.detect" || method == "settings.java.installed") {
            return library.catalog.detectJava(method.endsWith("installed"), reply);
        } else if (method == "settings.java.pinnable") {
            library.catalog.pinnableJava(reply);
            return;
        } else if (method == "settings.java.catalog") {
            library.catalog.javaCatalog(params, nullptr, reply);
            return;
        } else if (method == "settings.java.downloads") {
            return library.catalog.javaDownloads(params, reply);
        } else if (method == "settings.java.download.cancel") {
            return library.catalog.cancelJavaDownload(params.value("operationId").toString(), reply);
        } else if (method == "settings.java.download" || method == "settings.java.remove") {
            if (!active.isEmpty() || library.catalog.managingJava())
                return error(id, -32002, "Finish active Java operations and stop instances first");
            if (method == "settings.java.remove")
                return library.catalog.removeJava(params.value("id").toString(), reply);
            return library.catalog.downloadJava(params, reply);
        } else if (method == "instances.list") {
            auto* const settings = APPLICATION->settings();
            const bool withoutDays = settings->get("ShowGameTimeWithoutDays").toBool();
            result.insert("instances", library.instances(withoutDays));
            result.insert("groups", library.groups());
            result.insert("groupIcons", library.groupIcons());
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
            result.insert("customIcons", Sheep::customInstanceIcons());
        } else if (method == "instances.icons.list" || method == "instances.icons.import" || method == "instances.icons.remove") {
            QString failure;
            const auto icons = Sheep::instanceIcons(method, params, failure);
            return reply(icons, failure);
        } else if (method == "instances.undoTrash") {
            auto* instances = APPLICATION->instances();
            if (!instances->trashedSomething())
                return error(id, -32002, "No instance is available to restore.");
            if (library.staging())
                return error(id, -32002, "Wait for the current instance operation to finish.");
            const bool restored = instances->undoTrashInstance();
            instances->loadList();
            result.insert("restored", restored);
        } else if (method == "instances.resourceTarget") {
            QString failure;
            const auto target = Sheep::instanceResourceTarget(params, failure);
            return reply(target, failure);
        } else if (method == "instances.details") {
            QString failure;
            const auto details = library.details(params.value("instanceId").toString(), failure);
            return reply(details, failure);
        } else if (method == "instances.shortcutOptions" || method == "instances.shortcut") {
            const auto instanceId = params.value("instanceId").toString();
            if (active.contains(instanceId))
                return error(id, -32002, "Stop the instance before creating a shortcut");
            if (method == "instances.shortcut" && params.contains("profileId") && !accounts.loadError().isEmpty())
                return error(id, -32005, accounts.loadError());
            QString failure;
            const auto shortcut = method == "instances.shortcutOptions" ? library.shortcutOptions(instanceId, failure)
                                                                       : library.shortcut(instanceId, params, failure);
            return reply(shortcut, failure);
        } else if (method == "instances.settings" || method == "instances.settings.update" || method == "instances.content" ||
                   method == "instances.content.update" || method == "instances.servers.status" ||
                   method == "instances.content.uploadOptions" || method == "instances.content.upload" || method == "instances.downloads" ||
                   method == "instances.downloads.update" || method == "instances.versions" || method == "instances.versions.update" ||
                   method == "instances.versions.catalog" || method == "instances.versions.openFolder" ||
                   method == "instances.versions.downloadAll" || method == "instances.versions.downloadStatus" ||
                   method == "instances.versions.cancelDownload" || method == "instances.java.catalog" || method == "java.test") {
            if ((method.endsWith(".update") || method == "instances.versions.downloadAll") &&
                active.contains(params.value("instanceId").toString()))
                return error(id, -32002, "Stop the instance before editing it");
            if (method == "instances.versions.downloadAll" && !accounts.loadError().isEmpty())
                return error(id, -32005, accounts.loadError());
            return library.editor(method, params, reply);
        } else if (method == "versions.list") {
            if (params.contains("refresh") && !params.value("refresh").isBool())
                return error(id, -32602, "Specify a boolean refresh value");
            const bool loaders = params.value("includeLoaders").toBool();
            return library.catalog.versions([loaders, reply](QJsonObject result, QString error) {
                if (loaders && error.isEmpty())
                    result.insert("loaders", Sheep::installableLoaders());
                reply(result, error);
            }, params.value("refresh").toBool());
        } else if (method == "versions.loader") {
            return Sheep::loadLoaderVersions(params, reply);
        } else if (method == "packs.catalog") {
            return library.packs(params, reply);
        } else if (method == "java.list") {
            return library.catalog.javaList(reply);
        } else if (method == "java.select") {
            if (!params.value("path").isString())
                return error(id, -32602, "Specify a Java path or an empty string for automatic selection");
            if (!sessions.isEmpty())
                return error(id, -32002, "Stop active instances before changing Java");
            return library.catalog.selectJava(params.value("path").toString(), reply, params.value("preserveAutomatic").toBool());
        } else if (method == "instances.modpack.preview" || method == "instances.modpack.update") {
            if (active.contains(params.value("instanceId").toString()))
                return error(id, -32002, "Stop the instance before updating its modpack");
            return library.managedPack(method, params, reply);
        } else if (method == "instances.template") {
            result.insert("revision", library.templateRevision());
        } else if (method == "instances.creationRoots") {
            result = library.creationRoots();
        } else if (method == "instances.create" || method == "instances.import") {
            return library.create(params, method == "instances.import", reply);
        } else if (method == "groups.create" || method == "groups.rename" || method == "groups.remove" || method == "groups.icon") {
            return reply({}, library.editGroup(params, method));
        } else if (method == "instances.notes") {
            const auto instanceId = params.value("instanceId").toString();
            if (active.contains(instanceId))
                return error(id, -32002, "Stop the instance before editing it");
            QString failure;
            const auto saved = library.saveNotes(instanceId, params, failure);
            return reply(saved, failure);
        } else if (method == "instances.copy" || method == "instances.rename" || method == "instances.group" ||
                   method == "instances.remove" || method == "instances.memory" || method == "instances.icon") {
            const auto instanceId = params.value("instanceId").toString();
            if (active.contains(instanceId))
                return error(id, -32002, "Stop the instance before editing it");
            if (method == "instances.copy")
                return library.copy(instanceId, params, reply);
            if (method == "instances.rename") {
                QString failure;
                const auto renamed = library.rename(instanceId, params, failure);
                return reply(renamed, failure);
            }
            if (method == "instances.remove") {
                QString failure;
                const auto removed = library.remove(instanceId, params, failure);
                return reply(removed, failure);
            }
            return reply({}, library.edit(instanceId, params, method));
        } else if (method == "launch.start") {
            if (!accounts.loadError().isEmpty())
                return error(id, -32005, accounts.loadError());
            auto key = params.value("launchId").toString();
            auto instanceId = params.value("instanceId").toString();
            auto* instance = APPLICATION->instances()->getInstanceById(instanceId);
            if (key.isEmpty() || key.size() > 128 || !instance || instance->id() != instanceId)
                return error(id, -32602, "Invalid launch ID or unknown instance");
            if (params.contains("instanceUuid") && params.value("instanceUuid").toString() != instance->uuid())
                return error(id, -32002, "The instance associated with this shortcut has changed");
            if (sessions.contains(key) || active.contains(instanceId) || instance->isRunning())
                return error(id, -32002, "Launch ID or instance already active");

            QString lockError;
            auto lock = library.lockInstance(instanceId, lockError);
            if (!lock)
                return error(id, -32002, lockError);
            launchLocks.insert(instanceId, std::move(lock));

            auto* session = new Sheep::LaunchSession(instance, accounts, params, this);
            sessions.insert(key, session);
            active.insert(instanceId);
            connect(session, &Sheep::LaunchSession::launchEvent, this, [this, key](QJsonObject event) {
                event.insert("launchId", key);
                send({ { "method", "launch.event" }, { "params", event } });
            });
            connect(session, &Sheep::LaunchSession::finished, this, [this, session, key, instanceId] {
                sessions.remove(key);
                active.remove(instanceId);
                launchLocks.remove(instanceId);
                session->deleteLater();
                quitIfIdle();
            });
            if (auto failure = session->start(); !failure.isEmpty()) {
                sessions.remove(key);
                active.remove(instanceId);
                launchLocks.remove(instanceId);
                session->deleteLater();
                return error(id, -32003, failure);
            }
            result.insert("launchId", key);
            if (params.value("rememberAccount").toBool())
                result.insert("accountDefaultChanged", true);
        } else if (method == "launch.cancel" || method == "launch.respond") {
            auto* session = sessions.value(params.value("launchId").toString());
            if (!session)
                return error(id, -32602, "Unknown launch ID");
            if (method == "launch.cancel") {
                if (!session->cancel())
                    return error(id, -32004, "Unable to cancel this launch");
            } else if (!session->respond(params.value("promptId").toString(), params.value("response"))) {
                return error(id, -32602, "Invalid prompt or response");
            }
        } else {
            return error(id, -32601, "Unknown method");
        }
        send({ { "id", id }, { "result", result } });
    }

    QLocalServer listener;
    Sheep::Accounts accounts;
    Sheep::Library library;
    QLocalSocket* peer = nullptr;
    QHash<QString, Sheep::LaunchSession*> sessions;
    QSet<QString> active;
    QHash<QString, std::shared_ptr<Sheep::InstanceLock>> launchLocks;
    LocalPeer* shortcutPeer;
    bool ready = false;
    bool closing = false;
};
}  // namespace

int main(int argc, char** argv)
{
    Q_INIT_RESOURCE(multimc);
    // GPUI spawns us from a dispatch worker. Its blocked signal mask survives
    // exec, but Qt needs SIGCHLD to reap JavaCheck and the game processes.
    sigset_t signalsToUnblock;
    sigemptyset(&signalsToUnblock);
    sigaddset(&signalsToUnblock, SIGCHLD);
    pthread_sigmask(SIG_UNBLOCK, &signalsToUnblock, nullptr);

    if (argc == 5 && QByteArray(argv[1]) == "--forward-shortcut" && QByteArray(argv[3]) == "--request") {
        const QDir data(QFile::decodeName(argv[2]));
        const QByteArray request(argv[4]);
        if (!data.isAbsolute() || !data.exists(".sheep.lock") || request.size() > maxShortcut)
            return 2;
        ::umask(0077);
        QCoreApplication core(argc, argv);
        LocalPeer peer(nullptr, shortcutPeerId(data));
        return peer.sendMessage(request, 3000) ? 0 : 1;
    }

    if (argc != 5 || QByteArray(argv[1]) != "--socket" || QByteArray(argv[3]) != "--data") {
        qCritical("Usage: sheep-backend --socket /private/directory/rpc --data /absolute/data/root");
        return 2;
    }
    const QFileInfo socket(QFile::decodeName(argv[2]));
    const QDir data(QFile::decodeName(argv[4]));
    struct stat info {};
    if (!socket.isAbsolute() || ::lstat(QFile::encodeName(socket.absolutePath()).constData(), &info) != 0 ||
        !S_ISDIR(info.st_mode) || info.st_uid != ::geteuid() || (info.st_mode & 0077)) {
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
    char dirOption[] = "--dir";
    char* appArgs[] = { argv[0], dirOption, argv[4], nullptr };
    int appArgc = 3;
    Application app(appArgc, appArgs, Application::Mode::Backend);
    if (app.status() != Application::Initialized)
        return 1;
    Server server(data);
    if (!server.listen(socket.absoluteFilePath()))
        return 1;
    return app.exec();
}
