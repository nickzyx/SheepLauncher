#include "InstanceUpload.h"

#include <QCryptographicHash>
#include <QHostAddress>
#include <QJsonArray>
#include <QNetworkAccessManager>
#include <QNetworkProxy>
#include <QRegularExpression>

#include "Application.h"
#include "BuildConfig.h"
#include "InstanceContent.h"
#include "net/PasteUpload.h"
#include "screenshots/ImgurAPI.h"
#include "settings/SettingsObject.h"
#include "tasks/SequentialTask.h"

namespace Sheep {
namespace {

struct Destination {
    QUrl base;
    QString clientId;
    PasteUpload::Type paste;
    bool screenshots;
    bool loopback;

    QUrl endpoint() const { return screenshots ? base.resolved(QUrl("image")) : paste.endpoint(base.toString(QUrl::StripTrailingSlash)); }
};

bool isLoopback(const QUrl& url)
{
    return QHostAddress(url.host()).isLoopback();
}

bool validDestination(const QUrl& url)
{
    return url.isValid() && !url.host().isEmpty() && url.userInfo().isEmpty() && !url.hasQuery() && !url.hasFragment() &&
           (url.scheme() == "https" || (url.scheme() == "http" && isLoopback(url)));
}

bool validLink(const QString& text, const Destination& destination)
{
    const QUrl url(text, QUrl::StrictMode);
    return text.size() <= 2048 && url.isValid() && !url.host().isEmpty() && url.userInfo().isEmpty() &&
           (destination.loopback ? url.scheme() == destination.base.scheme() && url.host() == destination.base.host() &&
                                       url.port() == destination.base.port()
                                 : url.scheme() == "https");
}

Destination destination(bool screenshots)
{
    auto* settings = APPLICATION->settings();
    const PasteUpload::Type paste(settings->get("PastebinType").toInt());
    auto base = screenshots ? BuildConfig.IMGUR_BASE_URL : settings->get("PastebinCustomAPIBase").toString().trimmed();
    if (!screenshots && base.isEmpty() && paste.toInt() != static_cast<int>(PasteUpload::Type::Invalid)) {
        base = paste.defaultBase();
    }
    auto url = QUrl(base, QUrl::StrictMode);
    const auto mock = QUrl(qEnvironmentVariable("SHEEP_UPLOAD_MOCK_BASE"), QUrl::StrictMode);
    if (qEnvironmentVariableIsSet("SHEEP_UPLOAD_MOCK_BASE")) {
        url = validDestination(mock) && isLoopback(mock) ? mock : QUrl{};
    }
    if (screenshots && !url.path().endsWith('/')) {
        url.setPath(url.path() + '/');
    }
    const auto loopback = isLoopback(url);
    return {
        .base = url,
        .clientId = screenshots && !loopback ? BuildConfig.IMGUR_CLIENT_ID : QString{},
        .paste = paste,
        .screenshots = screenshots,
        .loopback = loopback,
    };
}

QString planRevision(const Destination& target, const QList<QPair<QString, QByteArray>>& files)
{
    QCryptographicHash digest(QCryptographicHash::Sha256);
    const auto add = [&digest](const QByteArray& bytes) {
        digest.addData(QByteArray::number(bytes.size()) + ':');
        digest.addData(bytes);
    };
    add(target.base.toEncoded());
    add(target.endpoint().toEncoded());
    add(target.screenshots ? "screenshots" : QByteArray::number(target.paste.toInt()));
    for (const auto& [name, bytes] : files) {
        add(name.toUtf8());
        add(bytes);
    }
    return QString::fromLatin1(digest.result().toHex());
}

}  // namespace

void instanceUpload(MinecraftInstance* instance,
                    const QJsonObject& params,
                    bool publish,
                    QObject* owner,
                    std::function<void(QJsonObject, QString)> reply)
{
    const auto target = destination(params.value("section").toString() == "screenshots");
    if (!validDestination(target.base) || !validDestination(target.endpoint()) ||
        (target.screenshots && !target.loopback && target.clientId.isEmpty()) ||
        (!target.screenshots && target.paste.toInt() == static_cast<int>(PasteUpload::Type::Invalid))) {
        reply({}, QObject::tr("Configure a supported upload service before uploading."));
        return;
    }
    QString error;
    const auto files = instanceUploadPayload(instance, params, error);
    if (files.isEmpty()) {
        reply({}, error.isEmpty() ? QObject::tr("No readable files were selected.") : error);
        return;
    }
    if (!target.screenshots && target.paste.value() == PasteUpload::Type::Mclogs && files.front().second.count('\n') > 25000) {
        reply({}, QObject::tr("This log exceeds the configured paste service’s 25,000-line limit."));
        return;
    }
    const auto revision = planRevision(target, files);
    if (!publish) {
        reply({ { "revision", revision }, { "host", target.endpoint().authority() }, { "count", files.size() } }, {});
        return;
    }
    if (revision != params.value("revision").toString()) {
        reply({}, QObject::tr("The selected files or upload service changed. Review the selection again."));
        return;
    }

    const auto jobName = QStringLiteral("Sheep content upload");
    if (owner->findChild<SequentialTask*>(jobName, Qt::FindDirectChildrenOnly)) {
        reply({}, QObject::tr("An upload is already in progress."));
        return;
    }
    auto* job = new SequentialTask(jobName);
    job->setParent(owner);
    auto* network = APPLICATION->network();
    if (target.loopback) {
        network = new QNetworkAccessManager(job);
        network->setProxy(QNetworkProxy::NoProxy);
    }
    const auto enqueue = [job, network](const Net::Request::Ptr& request) {
        request->setNetwork(network);
        request->restrictUpload();
        job->addTask(request);
    };
    QList<ScreenShot::Ptr> screenshots;
    QList<const QString*> urls;
    const ImgurAPI::AlbumResult* album = nullptr;
    if (target.screenshots) {
        for (const auto& [name, bytes] : files) {
            const auto screenshot = std::make_shared<ScreenShot>(QFileInfo(name));
            const auto [request, result] = ImgurAPI::makeUpload(screenshot, target.base, target.clientId, bytes);
            screenshots.append(screenshot);
            urls.append(result);
            enqueue(request);
        }
        if (screenshots.size() > 1) {
            const auto [request, result] = ImgurAPI::makeAlbum(screenshots, target.base, target.clientId);
            album = result;
            enqueue(request);
        }
    } else {
        const auto [request, result] =
            target.paste.make(QString::fromUtf8(files.front().second), target.base.toString(QUrl::StripTrailingSlash));
        urls.append(result);
        enqueue(request);
    }
    QObject::connect(job, &Task::finished, job, [job, urls, album, target, reply = std::move(reply)] {
        job->setObjectName({});
        job->deleteLater();
        if (job->wasSuccessful() && album && QRegularExpression("^[A-Za-z0-9]{1,64}$").match(album->id).hasMatch()) {
            const auto link = target.loopback ? target.base.resolved(QUrl(QStringLiteral("/a/") + album->id)).toString()
                                              : QStringLiteral("https://imgur.com/a/") + album->id;
            reply({ { "links", QJsonArray{ link } } }, {});
            return;
        }
        QJsonArray links;
        for (const auto* url : urls) {
            if (validLink(*url, target)) {
                links.append(*url);
            }
        }
        if (links.isEmpty()) {
            reply({}, QObject::tr("The upload service did not return a valid hosted link."));
            return;
        }
        reply({ { "links", links }, { "partial", !job->wasSuccessful() || album != nullptr } }, {});
        return;
    });
    job->start();
}

}  // namespace Sheep
