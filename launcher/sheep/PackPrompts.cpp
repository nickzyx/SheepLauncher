// SPDX-License-Identifier: GPL-3.0-only

#include "PackPrompts.h"

#include <QJsonArray>
#include <QTimer>
#include <QUuid>

namespace Sheep {
QString PackPrompts::show(QJsonObject state, Respond respond)
{
    Q_ASSERT(m_id.isEmpty());
    m_id = QUuid::createUuid().toString(QUuid::WithoutBraces);
    m_state = std::move(state);
    m_respond = std::move(respond);
    m_delay.start();
    if (m_disconnected) {
        QTimer::singleShot(0, this, &PackPrompts::disconnectFrontend);
    }
    return m_id;
}

void PackPrompts::update(const QString& id, QJsonObject state)
{
    if (!id.isEmpty() && id == m_id) {
        m_state = std::move(state);
    }
}

void PackPrompts::close(const QString& id)
{
    if (id == m_id) {
        m_id.clear();
        m_state = {};
        m_respond = {};
    }
}

QJsonObject PackPrompts::state() const
{
    if (m_id.isEmpty()) {
        return {};
    }
    auto result = m_state;
    result.insert("id", m_id);
    if (m_state.value("kind") == "trust") {
        result.insert("ready", m_delay.elapsed() >= 3000);
    }
    return result;
}

QString PackPrompts::respond(const QJsonObject& params)
{
    if (!m_respond || m_id != params.value("id").toString()) {
        return tr("This pack decision is no longer pending.");
    }
    // A reply can close this prompt and synchronously open the next one.
    const auto handler = m_respond;
    return handler(params);
}

void PackPrompts::disconnectFrontend()
{
    m_disconnected = true;
    if (m_respond) {
        respond({ { "id", m_id }, { "action", "cancel" } });
    }
}

void PackPrompts::attach(InstanceTask* task)
{
    connect(task, &Task::finished, this, [this] { close(m_id); });
    task->modrinthPrompt = [this](InstanceTask::PackDecision decision, const QStringList& paths, InstanceTask::PackAnswer answer) {
        const bool trust = decision == InstanceTask::PackDecision::Trust;
        QJsonArray items;
        for (const auto& path : paths) {
            items.append(QJsonObject{ { "name", path }, { "selected", false } });
        }
        show({ { "kind", trust ? "trust" : "modrinth" }, { "items", items } },
             [this, trust, answer = std::move(answer)](const QJsonObject& params) -> QString {
                 const auto action = params.value("action").toString();
                 if (action == "cancel") {
                     close(m_id);
                     answer(std::nullopt);
                     return {};
                 }
                 auto rows = m_state.value("items").toArray();
                 if (action == "accept") {
                     if (trust && (!params.value("trusted").toBool() || !state().value("ready").toBool())) {
                         return tr("Review the pack and confirm that you trust it.");
                     }
                     QStringList selected;
                     for (const auto& row : std::as_const(rows)) {
                         if (row.toObject().value("selected").toBool()) {
                             selected.append(row.toObject().value("name").toString());
                         }
                     }
                     close(m_id);
                     answer(selected);
                     return {};
                 }
                 const int index = params.value("index").toInt(-1);
                 const bool toggle = action == "toggle" && index >= 0 && index < rows.size();
                 if (trust || (!toggle && action != "all" && action != "none")) {
                     return tr("Invalid optional mod selection.");
                 }
                 for (qsizetype i = 0; i < rows.size(); ++i) {
                     if (!toggle || i == index) {
                         auto row = rows.at(i).toObject();
                         row.insert("selected", toggle ? !row.value("selected").toBool() : action == "all");
                         rows.replace(i, row);
                     }
                 }
                 m_state.insert("items", rows);
                 return {};
             });
    };
}
}  // namespace Sheep
