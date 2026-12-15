// SPDX-License-Identifier: GPL-3.0-only
#include "SkinLibrary.h"

#include <QBuffer>
#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QImage>
#include <QJsonArray>
#include <QJsonDocument>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QRegularExpression>
#include <QTimer>
#include <QUuid>

#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#include <cerrno>
#include <utility>

#include "Application.h"
#include "FileDescriptor.h"
#include "minecraft/auth/AccountList.h"
#include "minecraft/auth/Parsers.h"
#include "minecraft/skins/SkinList.h"
#include "settings/SettingsObject.h"

namespace Sheep {
namespace {

constexpr int g_directoryFlags = O_RDONLY | O_DIRECTORY | O_NOFOLLOW | O_CLOEXEC;
constexpr int g_readFlags = O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC;
constexpr int g_createFlags = O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW | O_CLOEXEC;
constexpr qsizetype g_maxIndexBytes = qsizetype{ 1024 } * 1024;
constexpr qsizetype g_pageSize = 24;

QString tr(const char* message)
{
    return QCoreApplication::translate("SkinLibrary", message);
}

class Descriptor {
   public:
    explicit Descriptor(int fd = -1) : m_fd(fd) {}
    ~Descriptor() { reset(-1); }
    Descriptor(const Descriptor&) = delete;
    Descriptor& operator=(const Descriptor&) = delete;
    Descriptor(Descriptor&& other) noexcept : m_fd(std::exchange(other.m_fd, -1)) {}
    int get() const { return m_fd; }
    explicit operator bool() const { return m_fd != -1; }
    void reset(int fd)
    {
        if (m_fd != -1) {
            ::close(m_fd);
        }
        m_fd = fd;
    }

   private:
    int m_fd;
};

QString absolutePath(QString path)
{
    if (!QDir::isAbsolutePath(path) || path.contains(QChar::Null) || path.split('/').contains("..")) {
        return {};
    }
    path = QDir::cleanPath(path);
#ifdef Q_OS_MACOS
    if (path.startsWith("/tmp/") || path == "/tmp" || path.startsWith("/var/") || path == "/var") {
        path.prepend("/private");
    }
#endif
    return path;
}

Descriptor openDirectory(const QString& path, bool create = false)
{
    if (path.isEmpty()) {
        return Descriptor();
    }
    Descriptor directory(openFile("/", g_directoryFlags));
    for (const auto& part : path.split('/', Qt::SkipEmptyParts)) {
        const auto name = QFile::encodeName(part);
        int child = openFileAt(directory.get(), name.constData(), g_directoryFlags);
        if (child == -1 && errno == ENOENT && create) {
            if (::mkdirat(directory.get(), name.constData(), 0700) == 0 || errno == EEXIST) {
                child = openFileAt(directory.get(), name.constData(), g_directoryFlags);
            }
        }
        directory.reset(child);
        if (!directory) {
            break;
        }
    }
    return directory;
}

QString skinName(const QString& filename)
{
    const QFileInfo info(filename);
    auto name = info.completeBaseName();
    if (info.fileName() != filename || info.suffix().compare("png", Qt::CaseInsensitive) != 0 || name.trimmed().isEmpty() ||
        name.startsWith('.') || name.toUtf8().size() > 200 || name.contains('\\') || name.contains(':')) {
        return {};
    }
    for (const auto character : name) {
        if (character.category() == QChar::Other_Control) {
            return {};
        }
    }
    return name;
}

Descriptor openRegular(int directory, const QString& filename)
{
    Descriptor file(openFileAt(directory, QFile::encodeName(filename).constData(), g_readFlags));
    struct stat info = {};
    if (!file || ::fstat(file.get(), &info) != 0 || !S_ISREG(info.st_mode) || info.st_nlink != 1) {
        return Descriptor();
    }
    return file;
}

QByteArray readSkin(int directory, const QString& filename)
{
    const auto descriptor = openRegular(directory, filename);
    QFile file;
    return descriptor && file.open(descriptor.get(), QIODevice::ReadOnly) ? SkinList::readSkinPng(file) : QByteArray();
}

QHash<QString, QString> modelIndex(int directory)
{
    const auto descriptor = openRegular(directory, "index.json");
    QFile file;
    if (!descriptor || !file.open(descriptor.get(), QIODevice::ReadOnly)) {
        return {};
    }
    const auto bytes = file.read(g_maxIndexBytes + 1);
    if (bytes.size() > g_maxIndexBytes) {
        return {};
    }
    QHash<QString, QString> models;
    const auto entries = QJsonDocument::fromJson(bytes).object().value("skins").toArray();
    for (const auto& entry : entries) {
        const auto skin = entry.toObject();
        const auto model = skin.value("model").toString();
        if (model == "SLIM" || model == "CLASSIC") {
            models.insert(skin.value("name").toString(), model);
        }
    }
    return models;
}

QJsonObject skinItem(const QString& filename, const QByteArray& png, const QHash<QString, QString>& models)
{
    const auto name = skinName(filename);
    const auto model = models.value(name, SkinList::inferredModel(filename) == SkinModel::SLIM ? "SLIM" : "CLASSIC");
    return { { "filename", filename }, { "name", name }, { "model", model }, { "png", QString::fromLatin1(png.toBase64()) } };
}

QByteArray temporarySkinName()
{
    return ".sheep-skin-" + QUuid::createUuid().toByteArray(QUuid::Id128);
}

bool publishFile(int directory, const QString& filename, const QByteArray& bytes, bool replaceIndex = false)
{
    const auto temporary = temporarySkinName();
    const Descriptor descriptor(openFileAt(directory, temporary.constData(), g_createFlags, 0600));
    if (!descriptor) {
        return false;
    }
    QFile file;
    const auto destination = QFile::encodeName(filename);
    const bool published = file.open(descriptor.get(), QIODevice::WriteOnly) && file.write(bytes) == bytes.size() && file.flush() &&
                           (replaceIndex ? ::renameat(directory, temporary.constData(), directory, destination.constData()) == 0
                                         : ::linkat(directory, temporary.constData(), directory, destination.constData(), 0) == 0);
    ::unlinkat(directory, temporary.constData(), 0);
    return published;
}

bool updateModel(int directory, const QString& oldName, const QString& newName, const QString& model)
{
    QJsonObject root;
    const auto index = openRegular(directory, "index.json");
    if (index) {
        QFile file;
        if (!file.open(index.get(), QIODevice::ReadOnly) || file.size() > g_maxIndexBytes) {
            return false;
        }
        root = QJsonDocument::fromJson(file.read(g_maxIndexBytes + 1)).object();
        if (!root.value("skins").isArray()) {
            return false;
        }
    } else {
        // openRegular also rejects existing files that are unsafe to replace.
        struct stat info = {};
        if (::fstatat(directory, "index.json", &info, AT_SYMLINK_NOFOLLOW) == 0 || errno != ENOENT) {
            return false;
        }
    }
    auto skins = root.value("skins").toArray();
    QJsonObject saved;
    for (qsizetype i = skins.size(); i > 0; --i) {
        const auto entry = skins.at(i - 1).toObject();
        const auto key = entry.value("name").toString();
        if (!oldName.isEmpty() && key == oldName) {
            saved = entry;
        }
        if (!key.isEmpty() && (key == oldName || key == newName)) {
            skins.removeAt(i - 1);
        }
    }
    if (!newName.isEmpty()) {
        saved.insert("name", newName);
        saved.insert("model", model);
        skins.append(saved);
    } else if (saved.isEmpty()) {
        return true;
    }
    root.insert("skins", skins);
    const auto data = QJsonDocument(root).toJson(QJsonDocument::Compact);
    return data.size() <= g_maxIndexBytes && publishFile(directory, "index.json", data, static_cast<bool>(index));
}

QJsonObject editSkin(int directory, const QJsonObject& params, bool remove, QString& error)
{
    const auto filename = params.value("filename").toString();
    const auto name = skinName(filename);
    const auto png = name.isEmpty() ? QByteArray{} : readSkin(directory, filename);
    if (png.isEmpty() || png.toBase64() != params.value("png").toString().toLatin1()) {
        error = tr("The selected file changed. Reopen the skin library and try again.");
        return {};
    }
    if (remove) {
        if (!params.value("confirmed").toBool()) {
            error = tr("Confirm deletion of the selected skin.");
            return {};
        }
        const auto image = QImage::fromData(png, "PNG").convertToFormat(QImage::Format_RGBA8888);
        const auto* accounts = APPLICATION->accounts();
        for (int i = 0; i < accounts->count(); ++i) {
            QBuffer activePng;
            activePng.setData(accounts->at(i)->accountData()->minecraftProfile.skin.data);
            activePng.open(QIODevice::ReadOnly);
            const auto bytes = SkinList::readSkinPng(activePng);
            if (bytes == png || (!bytes.isEmpty() && QImage::fromData(bytes, "PNG").convertToFormat(QImage::Format_RGBA8888) == image)) {
                error = tr("This skin is in use by a saved profile.");
                return {};
            }
        }
    }
    const auto newName = remove ? QString{} : params.value("name").toString().trimmed();
    const auto destination = newName + ".png";
    auto current = skinItem(filename, png, modelIndex(directory));
    if (!remove) {
        if (newName.isEmpty() || skinName(destination) != newName) {
            error = tr("Enter a new skin name without path separators.");
            return {};
        }
        if (newName == name) {
            return current;
        }
        if (!publishFile(directory, destination, png)) {
            error = tr("Could not rename this skin. Choose an unused name.");
            return {};
        }
    }
    const auto model = current.value("model").toString();
    const auto original = QFile::encodeName(filename);
    const auto pending = temporarySkinName();
    if (readSkin(directory, filename) != png || ::renameat(directory, original.constData(), directory, pending.constData()) != 0) {
        if (!remove) {
            ::unlinkat(directory, QFile::encodeName(destination).constData(), 0);
        }
        error = tr("Could not move the original skin. Check the skins folder and try again.");
        return {};
    }
    // A file may have been replaced between validating the selection and moving it.
    const bool changed = readSkin(directory, QFile::decodeName(pending)) != png;
    if (changed || !updateModel(directory, name, newName, model)) {
        // Restore without replacing anything that appeared at the original filename.
        if (::linkat(directory, pending.constData(), directory, original.constData(), 0) != 0) {
            error = tr("Could not restore the original skin. Reopen the library to see the current files.");
            return {};
        }
        ::unlinkat(directory, pending.constData(), 0);
        if (!remove) {
            ::unlinkat(directory, QFile::encodeName(destination).constData(), 0);
        }
        error = changed ? tr("The selected file changed. Reopen the skin library and try again.")
                        : tr("Could not save the skin index. Check the skins folder.");
        return {};
    }
    if (::unlinkat(directory, pending.constData(), 0) != 0) {
        error = tr("The library changed, but the original skin could not be removed. Check the skins folder.");
        return {};
    }
    return remove ? QJsonObject{} : skinItem(destination, png, { { newName, model } });
}

using SkinReply = std::function<void(QJsonObject, const QString&)>;

void downloadBytes(const QObject* owner, const QUrl& url, std::function<void(QByteArray)> receive)
{
    QNetworkRequest request(url);
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::ManualRedirectPolicy);
    request.setAttribute(QNetworkRequest::CookieLoadControlAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::CookieSaveControlAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::AuthenticationReuseAttribute, QNetworkRequest::Manual);
    request.setAttribute(QNetworkRequest::CacheSaveControlAttribute, false);
    request.setAttribute(QNetworkRequest::CacheLoadControlAttribute, QNetworkRequest::AlwaysNetwork);
    auto* download = APPLICATION->network()->get(request);
    constexpr int limit = 256 * 1024;
    download->setReadBufferSize(limit + 1);
    QObject::connect(download, &QNetworkReply::readyRead, download, [download] {
        if (download->bytesAvailable() > limit) {
            download->abort();
        }
    });
    QObject::connect(download, &QNetworkReply::finished, owner, [download, receive = std::move(receive)] {
        download->deleteLater();
        if (download->error() != QNetworkReply::NoError || download->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt() != 200 ||
            download->bytesAvailable() > limit) {
            receive({});
            return;
        }
        receive(download->read(limit));
    });
    QTimer::singleShot(15000, download, [download] {
        if (download->isRunning()) {
            download->abort();
        }
    });
}

void downloadTexture(const QObject* owner,
                     const QUrl& url,
                     const QString& name,
                     const QString& model,
                     const QString& directory,
                     const SkinReply& reply)
{
    downloadBytes(owner, url, [directory, name, model, reply](QByteArray data) {
        if (data.isEmpty()) {
            reply({}, tr("Could not download the skin. Use a direct HTTPS image link."));
            return;
        }
        QBuffer source(&data);
        source.open(QIODevice::ReadOnly);
        const auto png = SkinList::readSkinPng(source);
        if (png.isEmpty()) {
            reply({}, tr("Skin images must be 64 × 64 or 64 × 32 PNG files."));
            return;
        }
        if (directory != absolutePath(QDir(APPLICATION->settings()->get("SkinsDir").toString()).absolutePath())) {
            reply({}, tr("The skins folder changed. Try again."));
            return;
        }
        const auto parent = openDirectory(directory, true);
        const auto filename = name + ".png";
        if (!parent || skinName(filename) != name) {
            reply({}, tr("Could not save a skin with this name."));
            return;
        }
        const auto old = readSkin(parent.get(), filename);
        if (old != png && !publishFile(parent.get(), filename, png)) {
            reply({}, tr("Could not import the skin. A file with this name may already exist."));
            return;
        }
        if (!model.isEmpty() && !updateModel(parent.get(), {}, name, model)) {
            if (old != png) {
                ::unlinkat(parent.get(), QFile::encodeName(filename).constData(), 0);
            }
            reply({}, tr("Could not save the skin model."));
            return;
        }
        reply(skinItem(filename, png, modelIndex(parent.get())), {});
    });
}

QJsonObject exportSkin(const QJsonObject& params, QString& error)
{
    const QFileInfo selection(absolutePath(params.value("path").toString()));
    if (skinName(selection.fileName()).isEmpty()) {
        error = tr("Choose a destination ending in .png.");
        return {};
    }
    const auto decoded = QByteArray::fromBase64Encoding(params.value("png").toString().toLatin1(), QByteArray::AbortOnBase64DecodingErrors);
    QBuffer source;
    if (!decoded) {
        error = tr("Could not read the selected skin.");
        return {};
    }
    source.setData(decoded.decoded);
    source.open(QIODevice::ReadOnly);
    const auto png = SkinList::readSkinPng(source);
    const auto parent = openDirectory(selection.absolutePath());
    if (png.isEmpty() || !parent || !publishFile(parent.get(), selection.fileName(), png)) {
        error = tr("Could not save the skin. Choose a writable folder and a new filename.");
    }
    return {};
}

}  // namespace

void downloadSkin(const QObject* owner, const QJsonObject& params, const SkinReply& reply)
{
    const auto value = params.value("source").toString().trimmed();
    const auto directory = absolutePath(QDir(APPLICATION->settings()->get("SkinsDir").toString()).absolutePath());
    if (params.value("player").toBool()) {
        static const QRegularExpression s_username(R"(\A[A-Za-z0-9_]{1,16}\z)");
        if (!s_username.match(value).hasMatch()) {
            reply({}, tr("Enter a Minecraft player name of up to 16 letters, digits or underscores."));
            return;
        }
        const QUrl lookup("https://api.minecraftservices.com/minecraft/profile/lookup/name/" + value);
        downloadBytes(owner, lookup, [owner, value, directory, reply](const QByteArray& data) {
            const auto id = QJsonDocument::fromJson(data).object().value("id").toString();
            static const QRegularExpression s_uuid(R"(\A[0-9a-fA-F]{32}\z)");
            if (!s_uuid.match(id).hasMatch()) {
                reply({}, tr("Could not find this Minecraft player."));
                return;
            }
            const QUrl profile("https://sessionserver.mojang.com/session/minecraft/profile/" + id);
            downloadBytes(owner, profile, [owner, id, value, directory, reply](const QByteArray& bytes) {
                MinecraftProfile player;
                static const QRegularExpression s_texture(R"(\Ahttps://textures\.minecraft\.net/texture/[0-9a-fA-F]{1,64}\z)");
                if (!Parsers::parseMinecraftProfileMojang(bytes, player) || id.compare(player.id, Qt::CaseInsensitive) != 0 ||
                    !s_texture.match(player.skin.url).hasMatch()) {
                    reply({}, tr("Could not load this player’s Minecraft skin."));
                    return;
                }
                const auto* const model = player.skin.variant.toUpper() == "SLIM" ? "SLIM" : "CLASSIC";
                downloadTexture(owner, QUrl(player.skin.url), value, model, directory, reply);
            });
        });
        return;
    }
    const QUrl url(value, QUrl::StrictMode);
    if (value.size() > 4096 || !url.isValid() || url.scheme() != "https" || url.host().isEmpty() || !url.userInfo().isEmpty() ||
        url.hasFragment()) {
        reply({}, tr("Enter a direct HTTPS link to a PNG skin."));
        return;
    }
    auto name = url.fileName();
    if (name.endsWith(".png", Qt::CaseInsensitive)) {
        name.chop(4);
    }
    if (name.isEmpty() || skinName(name + ".png") != name) {
        name = "Downloaded skin";
    }
    downloadTexture(owner, url, name, {}, directory, reply);
}

QJsonObject skinLibrary(const QString& method, const QJsonObject& params, QString& error)
{
    if (method == "skins.export") {
        return exportSkin(params, error);
    }

    const auto directory = absolutePath(QDir(APPLICATION->settings()->get("SkinsDir").toString()).absolutePath());
    const auto parent = openDirectory(directory, true);
    if (!parent) {
        error = tr("Could not open the skins folder without following links.");
        return {};
    }

    if (method == "skins.rename" || method == "skins.delete") {
        return editSkin(parent.get(), params, method == "skins.delete", error);
    }

    const auto models = modelIndex(parent.get());
    if (method == "skins.list") {
        const auto after = params.value("after").toString();
        QJsonArray items;
        QString next;
        for (const auto& filename : SkinList::skinFiles(QDir(directory))) {
            if ((!after.isEmpty() && filename <= after) || skinName(filename).isEmpty()) {
                continue;
            }
            const auto png = readSkin(parent.get(), filename);
            if (png.isEmpty()) {
                continue;
            }
            items.append(skinItem(filename, png, models));
            if (items.size() == g_pageSize) {
                next = filename;
                break;
            }
        }
        return { { "directory", directory }, { "items", items }, { "next", next } };
    }

    const QFileInfo selection(absolutePath(params.value("path").toString()));
    const auto name = skinName(selection.fileName());
    const auto source = openDirectory(selection.absolutePath());
    if (name.isEmpty() || !source) {
        error = tr("Choose a readable PNG skin file.");
        return {};
    }
    const auto png = readSkin(source.get(), selection.fileName());
    if (png.isEmpty()) {
        error = tr("Choose a 64 × 64 or 64 × 32 Minecraft PNG skin.");
        return {};
    }

    const auto filename = name + ".png";
    if (readSkin(parent.get(), filename) != png && !publishFile(parent.get(), filename, png)) {
        error = tr("Could not import the skin. A file with this name may already exist.");
        return {};
    }
    return skinItem(filename, png, models);
}

}  // namespace Sheep
