// SPDX-License-Identifier: GPL-3.0-only

#include "FtbAppImport.h"

#include <dirent.h>
#include <sys/stat.h>
#include <unistd.h>

#include <QBuffer>
#include <QDir>
#include <QDirListing>
#include <QFile>
#include <QFileInfo>
#include <QImageReader>
#include <QJsonArray>
#include <QJsonDocument>
#include <QRegularExpression>
#include <QSet>
#include <QStringDecoder>
#include <QUuid>
#include <QtConcurrentRun>
#include <algorithm>
#include <array>
#include <cerrno>
#include <memory>
#include <utility>

#include "Commandline.h"
#include "FileDescriptor.h"
#include "JavaCommon.h"
#include "minecraft/ModLoaderType.h"
#include "settings/INIFile.h"

namespace Sheep {
namespace {

constexpr int g_directoryFlags = O_RDONLY | O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW;
constexpr int g_readFlags = O_RDONLY | O_CLOEXEC | O_NOFOLLOW | O_NONBLOCK;
constexpr qsizetype g_maxMetadata = 1024LL * 1024;
constexpr qsizetype g_maxIcon = 8LL * 1024 * 1024;
constexpr int g_maxIconDimension = 4096;
constexpr int g_previewDimension = 128;
constexpr int g_maxCopyDepth = 64;
using CopyBuffer = std::array<char, 64UL * 1024>;

QString tr(const char* message)
{
    return QCoreApplication::translate("FtbAppImport", message);
}

class Descriptor {
   public:
    explicit Descriptor(int descriptor) : m_fd(descriptor) {}
    Descriptor(Descriptor&& other) noexcept : m_fd(std::exchange(other.m_fd, -1)) {}
    ~Descriptor()
    {
        if (m_fd >= 0) {
            ::close(m_fd);
        }
    }
    int get() const { return m_fd; }

   private:
    int m_fd;
};

Descriptor openDirectoryAt(int directory, const char* name)
{
    return Descriptor(openFileAt(directory, name, g_directoryFlags));
}

Descriptor openDirectory(const QString& path)
{
    // Walk the canonical path without following a link substituted into a parent directory.
    int parent = openFile("/", g_directoryFlags);
    for (const auto& component : path.split('/', Qt::SkipEmptyParts)) {
        const Descriptor previous(parent);
        if (parent < 0) {
            return Descriptor(-1);
        }
        parent = openFileAt(previous.get(), QFile::encodeName(component).constData(), g_directoryFlags);
    }
    return Descriptor(parent);
}

QByteArray readFile(int parent, const char* name, qsizetype limit)
{
    if (parent < 0) {
        return {};
    }
    const Descriptor source(openFileAt(parent, name, g_readFlags));
    struct stat info = {};
    QFile file;
    if (source.get() < 0 || ::fstat(source.get(), &info) != 0 || !S_ISREG(info.st_mode) || info.st_nlink != 1 || info.st_size <= 0 ||
        info.st_size > limit || !file.open(source.get(), QIODevice::ReadOnly)) {
        return {};
    }
    const auto bytes = file.read(limit + 1);
    return bytes.size() == info.st_size && file.error() == QFileDevice::NoError ? bytes : QByteArray{};
}

QJsonObject readObject(int parent, const char* name)
{
    return QJsonDocument::fromJson(readFile(parent, name, g_maxMetadata)).object();
}

QString automaticDirectory(const QString& home)
{
#ifdef Q_OS_MACOS
    const QDir root(QDir(home).filePath("Library/Application Support/.ftba"));
#else
    const QDir root(QDir(home).filePath(".ftba"));
#endif
    const auto path = ftbAppDirectory(root.path());
    if (path.isEmpty()) {
        return {};
    }
    const auto directory = openDirectory(path);
    if (directory.get() < 0) {
        return {};
    }
    for (const auto* location : { "storage", "bin" }) {
        const auto settings = openDirectoryAt(directory.get(), location);
        const auto configured = readObject(settings.get(), "settings.json").value("instanceLocation").toString();
        if (const auto canonical = ftbAppDirectory(configured); !canonical.isEmpty()) {
            return canonical;
        }
    }
    return {};
}

bool validVersion(const QString& version)
{
    static const QRegularExpression s_version(QStringLiteral(R"(\A[A-Za-z0-9_+.-]{1,128}\z)"));
    return version != "." && version != ".." && s_version.match(version).hasMatch();
}

struct Loader {
    QString uid;
    QString name;
    QString version;
};

std::optional<Loader> makeLoader(const QString& name, const QString& version)
{
    const auto type = ModLoaderType::fromString(name.trimmed().toLower());
    if (!type.isValid() || !validVersion(version)) {
        return {};
    }
    if (const auto uid = type.componentId()) {
        return Loader{ .uid = *uid, .name = type.displayName(), .version = version };
    }
    return {};
}

std::optional<Loader> loaderFromVersionFile(int directory)
{
    for (const auto& entry : readObject(directory, "version.json").value("targets").toArray()) {
        const auto target = entry.toObject();
        if (auto loader = makeLoader(target.value("name").toString(), target.value("version").toString().trimmed())) {
            return loader;
        }
    }
    return {};
}

constexpr std::array<QByteArrayView, 4> g_iconFormats{ "png", "jpeg", "gif", "webp" };

QByteArray pngIcon(QByteArray bytes, QByteArrayView format)
{
    QBuffer input(&bytes);
    if (bytes.isEmpty() || !input.open(QIODevice::ReadOnly)) {
        return {};
    }
    QImageReader reader(&input, format.toByteArray());
    const auto detected = reader.format();
    if (!std::ranges::contains(g_iconFormats, QByteArrayView(detected))) {
        return {};
    }
    const auto size = reader.size();
    if (size.isEmpty() || size.width() > g_maxIconDimension || size.height() > g_maxIconDimension) {
        return {};
    }
    if (size.width() > g_previewDimension || size.height() > g_previewDimension) {
        reader.setScaledSize(size.scaled(g_previewDimension, g_previewDimension, Qt::KeepAspectRatio));
    }
    QByteArray png;
    QBuffer output(&png);
    if (const auto image = reader.read(); image.isNull() || !output.open(QIODevice::WriteOnly) || !image.save(&output, "PNG")) {
        return {};
    }
    return png;
}

QByteArray packIcon(int directory, int appData)
{
    if (auto icon = pngIcon(readFile(directory, "folder.jpg", g_maxIcon), {}); !icon.isEmpty()) {
        return icon;
    }
    const auto logo = readFile(appData, "logo", g_maxIcon);
    if (logo.isEmpty() || static_cast<unsigned char>(logo.at(0)) >= g_iconFormats.size()) {
        return {};
    }
    return pngIcon(logo.mid(1), g_iconFormats.at(static_cast<unsigned char>(logo.at(0))));
}

struct Pack {
    QString name;
    QString mcVersion;
    QString packVersion;
    QString jvmArgs;
    qint64 playtime = 0;
    std::optional<Loader> loader;
    QByteArray iconPng;
    bool skippedJvmArgs = false;
    bool unsupportedLoader = false;
};

bool validImportedJvmArgs(const QString& args)
{
    if (args.size() > 64LL * 1024 || args.contains(QChar::Null) || !JavaCommon::jvmArgsError(args).isEmpty()) {
        return false;
    }
    return std::ranges::none_of(Commandline::splitArgs(args), [](const QString& token) {
        return token.startsWith('@') || token.startsWith("-javaagent:") || token.startsWith("-agentlib:") ||
               token.startsWith("-agentpath:") || token.startsWith("-Xrun") || token.startsWith("-XX:OnError=") ||
               token.startsWith("-XX:OnOutOfMemoryError=") || token.startsWith("-XX:Flags=") || token.startsWith("-XX:VMOptionsFile=");
    });
}

Result<Pack> readPack(int directory)
{
    const auto root = readObject(directory, "instance.json");
    const auto name = root.value("name").toString().trimmed();
    const auto mcVersion = root.value("mcVersion").toString().trimmed();
    static const QRegularExpression s_controls(QStringLiteral("[\\x00-\\x1f]"));
    if (name.isEmpty() || name.size() > 128 || name.contains(s_controls) || !validVersion(mcVersion)) {
        return std::unexpected(tr("The FTB App folder has missing or invalid instance metadata."));
    }

    const auto appData = openDirectoryAt(directory, ".ftbapp");
    const auto modLoader = root.value("modLoader").toString().trimmed();
    const auto separator = modLoader.indexOf('-');
    auto loader = separator >= 0 ? makeLoader(modLoader.left(separator), modLoader.sliced(separator + 1).trimmed()) : std::nullopt;
    if (!loader) {
        loader = loaderFromVersionFile(appData.get());
    }
    if (!loader) {
        loader = loaderFromVersionFile(directory);
    }

    const auto args = JavaCommon::normalizeJvmArgs(root.value("jvmArgs").toString()).trimmed();
    const bool validArgs = validImportedJvmArgs(args);
    return Pack{
        .name = name,
        .mcVersion = mcVersion,
        .packVersion = root.value("version").toString().trimmed().left(128),
        .jvmArgs = validArgs ? args : QString{},
        .playtime = std::max<qint64>(0, root.value("totalPlayTime").toInteger() / 1000),
        .loader = loader,
        .iconPng = packIcon(directory, appData.get()),
        .skippedJvmArgs = !validArgs,
        .unsupportedLoader = !loader && !modLoader.isEmpty() && modLoader.compare("vanilla", Qt::CaseInsensitive) != 0,
    };
}

bool containsPath(const QString& ancestor, const QString& path)
{
    // Canonical names alone cannot identify an overlapping tree on a
    // case-insensitive volume or when the same directory has another mount path.
    struct stat root = {};
    if (::stat(QFile::encodeName(ancestor).constData(), &root) != 0) {
        return false;
    }
    for (auto current = path;; current = QFileInfo(current).absolutePath()) {
        struct stat info = {};
        if (::stat(QFile::encodeName(current).constData(), &info) == 0 && root.st_dev == info.st_dev && root.st_ino == info.st_ino) {
            return true;
        }
        if (current == "/") {
            return false;
        }
    }
}

// Open each entry relative to its parent and verify the opened file. A linked or
// replaced entry must never redirect a read or write outside the two trees.
Result<> copyContents(int sourceDirectory, int destinationDirectory, CopyBuffer& buffer, int depth)
{
    if (depth >= g_maxCopyDepth) {
        return std::unexpected(tr("The FTB App instance contains folders nested too deeply."));
    }
    const int reader = openFileAt(sourceDirectory, ".", g_directoryFlags);
    const std::unique_ptr<DIR, decltype(&::closedir)> entries(reader < 0 ? nullptr : ::fdopendir(reader), ::closedir);
    if (!entries) {
        const Descriptor closeReader(reader);
        return std::unexpected(tr("Could not read an FTB App instance folder."));
    }

    for (;;) {
        errno = 0;
        const auto* entry = ::readdir(entries.get());
        if (!entry) {
            return errno == 0 ? Result<>{} : std::unexpected(tr("Could not read an FTB App instance folder."));
        }
        const QByteArray name(std::data(entry->d_name));
        if (name == "." || name == "..") {
            continue;
        }
        QStringDecoder decodeName(QStringDecoder::Utf8, QStringDecoder::Flag::Stateless);
        const QString decoded = decodeName(name);
        if (decodeName.hasError()) {
            return std::unexpected(tr("An FTB App instance filename cannot be represented on this system."));
        }
        struct stat info = {};
        if (::fstatat(sourceDirectory, name.constData(), &info, AT_SYMLINK_NOFOLLOW) != 0) {
            return std::unexpected(tr("An FTB App instance file is no longer available."));
        }
        if (S_ISDIR(info.st_mode)) {
            const auto child = openDirectoryAt(sourceDirectory, name.constData());
            if (child.get() < 0 || ::mkdirat(destinationDirectory, name.constData(), 0700) != 0) {
                return std::unexpected(tr("Could not copy an FTB App instance folder."));
            }
            const auto target = openDirectoryAt(destinationDirectory, name.constData());
            if (target.get() < 0) {
                return std::unexpected(tr("Could not open the imported FTB App instance folder."));
            }
            TRY(copyContents(child.get(), target.get(), buffer, depth + 1));
            continue;
        }
        if (!S_ISREG(info.st_mode) || info.st_nlink != 1) {
            return std::unexpected(tr("FTB App instances containing links or special files cannot be imported."));
        }
        const Descriptor input(openFileAt(sourceDirectory, name.constData(), g_readFlags));
        QFile from;
        if (input.get() < 0 || ::fstat(input.get(), &info) != 0 || !S_ISREG(info.st_mode) || info.st_nlink != 1 ||
            !from.open(input.get(), QIODevice::ReadOnly)) {
            return std::unexpected(tr("Could not read an FTB App instance file."));
        }
        const Descriptor output(openFileAt(destinationDirectory, name.constData(), O_WRONLY | O_CREAT | O_EXCL | O_CLOEXEC | O_NOFOLLOW,
                                           0600U | (static_cast<unsigned int>(info.st_mode) & S_IXUSR)));
        QFile to;
        if (output.get() < 0 || !to.open(output.get(), QIODevice::WriteOnly)) {
            return std::unexpected(tr("Could not create an imported FTB App instance file."));
        }
        qint64 copied = 0;
        while (copied < info.st_size) {
            const auto count = from.read(buffer.data(), std::min<qint64>(buffer.size(), info.st_size - copied));
            if (count <= 0 || to.write(buffer.data(), count) != count) {
                return std::unexpected(tr("Could not copy an FTB App instance file."));
            }
            copied += count;
        }
        if (from.read(buffer.data(), 1) != 0 || !to.flush()) {
            return std::unexpected(tr("An FTB App instance file changed during import or could not be saved."));
        }
    }
}

Result<> writeProfile(const QDir& staging, const Pack& pack, const QString& name, const QString& icon)
{
    QJsonArray components{ QJsonObject{ { "uid", "net.minecraft" }, { "version", pack.mcVersion }, { "important", true } } };
    if (pack.loader) {
        components.append(QJsonObject{
            { "uid", pack.loader->uid },
            { "version", pack.loader->version },
            { "important", true },
        });
    }
    const auto data = QJsonDocument(QJsonObject{ { "formatVersion", 1 }, { "components", components } }).toJson();
    QFile profile(staging.filePath("mmc-pack.json"));
    if (!profile.open(QIODevice::WriteOnly | QIODevice::NewOnly) || profile.write(data) != data.size() || !profile.flush()) {
        return std::unexpected(tr("Could not save the imported game and mod loader versions."));
    }

    INIFile config;
    config.set("InstanceType", QString("OneSix"));
    config.set("name", name);
    config.set("iconKey", icon);
    config.set("uuid", QUuid::createUuid().toString(QUuid::Id128));
    config.set("totalTimePlayed", pack.playtime);
    if (!pack.jvmArgs.isEmpty()) {
        config.set("OverrideJavaArgs", true);
        config.set("JvmArgs", pack.jvmArgs);
    }
    if (!config.saveFile(staging.filePath("instance.cfg"))) {
        return std::unexpected(tr("Could not save the imported FTB App instance settings."));
    }
    return {};
}

}  // namespace

QString ftbAppDirectory(const QString& path)
{
    if (!path.startsWith('/') || path.contains(QChar::Null)) {
        return {};
    }
    const QFileInfo directory(QDir::cleanPath(path));
    if (!directory.isDir() || !directory.isReadable() || directory.isSymLink()) {
        return {};
    }
    const auto canonical = directory.canonicalFilePath();
    return !canonical.isEmpty() && openDirectory(canonical).get() >= 0 ? canonical : QString{};
}

QJsonObject listFtbAppInstances(const QString& home, const QString& selectedDirectory)
{
    const auto detected = automaticDirectory(home);
    const auto selected = ftbAppDirectory(selectedDirectory);
    QSet<QString> seen;
    QJsonArray items;
    for (const auto& path : { selected, detected }) {
        if (path.isEmpty() || seen.contains(path)) {
            continue;
        }
        seen.insert(path);
        const auto root = openDirectory(path);
        if (root.get() < 0) {
            continue;
        }
        using Flag = QDirListing::IteratorFlag;
        for (const auto& entry : QDirListing(path, Flag::DirsOnly | Flag::IncludeHidden)) {
            const auto child = QFile::encodeName(entry.fileName());
            const auto directory = openDirectoryAt(root.get(), child.constData());
            if (directory.get() < 0) {
                continue;
            }
            const auto pack = readPack(directory.get());
            if (!pack) {
                continue;
            }
            QJsonObject item{
                { "path", entry.absoluteFilePath() },
                { "name", pack->name },
                { "mcVersion", pack->mcVersion },
                { "version", pack->packVersion },
                { "loader", pack->loader ? pack->loader->name + ' ' + pack->loader->version : QString{} },
            };
            if (!pack->iconPng.isEmpty()) {
                item.insert("iconPng", QString::fromLatin1(pack->iconPng.toBase64()));
            }
            items.append(item);
        }
    }
    return { { "directory", selected.isEmpty() ? detected : selected }, { "items", items } };
}

bool canStageFtbAppImport(const QString& source, const QString& creationRoot)
{
    return !source.isEmpty() && !creationRoot.isEmpty() && !containsPath(source, creationRoot) &&
           !containsPath(QDir(creationRoot).filePath(".tmp"), source);
}

Result<FtbAppImportResult> importFtbAppInstance(const QString& source, const QString& staging, const QString& name, const QString& icon)
{
    if (ftbAppDirectory(source) != source || ftbAppDirectory(staging) != staging || staging.isEmpty() || source.isEmpty() ||
        containsPath(source, staging) || containsPath(staging, source)) {
        return std::unexpected(tr("The selected FTB App instance folder is unavailable or overlaps the import destination."));
    }
    const auto from = openDirectory(source);
    const auto to = openDirectory(staging);
    if (from.get() < 0 || to.get() < 0) {
        return std::unexpected(tr("Could not open the FTB App source or import destination."));
    }

    TRY_INTO(const auto pack, readPack(from.get()));
    if (::mkdirat(to.get(), "minecraft", 0700) != 0) {
        return std::unexpected(tr("Could not create a game folder for the FTB App instance."));
    }
    const auto game = openDirectoryAt(to.get(), "minecraft");
    if (game.get() < 0) {
        return std::unexpected(tr("Could not open the game folder for the FTB App instance."));
    }

    CopyBuffer buffer{};
    TRY(copyContents(from.get(), game.get(), buffer, 0));
    TRY(writeProfile(QDir(staging), pack, name, icon));
    return FtbAppImportResult{
        .iconPng = pack.iconPng,
        .skippedJvmArgs = pack.skippedJvmArgs,
        .unsupportedLoader = pack.unsupportedLoader,
    };
}

LocalFtbAppImport::LocalFtbAppImport(QString source) : m_source(std::move(source)) {}

LocalFtbAppImport::~LocalFtbAppImport()
{
    // Common staging removes failed copies. It can leave staging after a commit
    // retry fails, so clean up our uncommitted directory once the work finishes.
    m_import.waitForFinished();
    if (!m_stagingPath.isEmpty() && !QFileInfo(m_stagingPath).isSymLink()) {
        QDir(m_stagingPath).removeRecursively();
    }
}

void LocalFtbAppImport::executeTask()
{
    setStatus(tr("Copying the FTB App instance…"));
    setAbortable(false);
    connect(&m_import, &QFutureWatcher<Result<FtbAppImportResult>>::finished, this, [this] {
        const auto result = m_import.result();
        if (!result) {
            emitFailed(result.error());
            return;
        }
        m_iconPng = result->iconPng;
        if (result->skippedJvmArgs) {
            logWarning(tr("The imported JVM arguments were invalid or unsupported and were skipped."));
        }
        if (result->unsupportedLoader) {
            logWarning(tr("The FTB App instance listed an unrecognized or invalid mod loader."));
        }
        emitSucceeded();
    });
    m_import.setFuture(QtConcurrent::run(importFtbAppInstance, m_source, m_stagingPath, name(), m_instIcon));
}

}  // namespace Sheep
