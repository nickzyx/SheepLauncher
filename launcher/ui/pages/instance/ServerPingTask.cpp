#include <QElapsedTimer>
#include <QTimer>

#include <Json.h>
#include "McClient.h"
#include "McResolver.h"
#include "Result.h"
#include "ServerPingTask.h"

namespace {
unsigned getOnlinePlayers(const QJsonObject& data)
{
    auto res = Json::requireObject(data, "players").and_then([](const auto& v) { return Json::requireInteger(v, "online"); });
    if (!res) {
        return 0;
    }
    return res.value();
}
}  // namespace

void ServerPingTask::executeTask()
{

    // Resolve the actual IP and port for the server
    McResolver* resolver = new McResolver(this, m_domain, m_port);
    QTimer::singleShot(5000, this, [this] {
        if (isRunning())
            emitFailed(tr("The server did not respond in time."));
    });
    connect(this, &Task::finished, resolver, &QObject::deleteLater);
    connect(resolver, &McResolver::succeeded, this, [this](QString ip, int port) {

        // Now that we have the IP and port, query the server
        if (!isRunning() || port <= 0 || port > 65535)
            return;
        McClient* client = new McClient(this, m_domain, ip, port);
        connect(this, &Task::finished, client, &QObject::deleteLater);
        QElapsedTimer clock;
        clock.start();

        connect(client, &McClient::succeeded, this, [this, clock](QJsonObject data) {
            if (!isRunning())
                return;
            responseMilliseconds = clock.elapsed();
            statusResponse = data;
            m_outputOnlinePlayers = getOnlinePlayers(data);
            emitSucceeded();
        });
        connect(client, &McClient::failed, this, [this](QString error) {
            if (isRunning())
                emitFailed(error);
        });

        // Delete McClient object when done
        connect(client, &McClient::finished, this, [client]() { client->deleteLater(); });
        client->getStatusData();
    });
    connect(resolver, &McResolver::failed, this, [this](QString error) {
        if (isRunning())
            emitFailed(error);
    });

    // Delete McResolver object when done
    connect(resolver, &McResolver::finished, resolver, &McResolver::deleteLater);
    resolver->ping();
}
