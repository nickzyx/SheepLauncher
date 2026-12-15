// SPDX-License-Identifier: GPL-3.0-only
/*
 *  Prism Launcher - Minecraft Launcher
 *  Copyright (c) 2022 Jamie Mansfield <jmansfield@cadixdev.org>
 *
 *  This program is free software: you can redistribute it and/or modify
 *  it under the terms of the GNU General Public License as published by
 *  the Free Software Foundation, version 3.
 *
 *  This program is distributed in the hope that it will be useful,
 *  but WITHOUT ANY WARRANTY; without even the implied warranty of
 *  MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 *  GNU General Public License for more details.
 *
 *  You should have received a copy of the GNU General Public License
 *  along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * This file incorporates work covered by the following copyright and
 * permission notice:
 *
 *      Copyright 2021 Jamie Mansfield <jmansfield@cadixdev.org>
 *
 *      Licensed under the Apache License, Version 2.0 (the "License");
 *      you may not use this file except in compliance with the License.
 *      You may obtain a copy of the License at
 *
 *          http://www.apache.org/licenses/LICENSE-2.0
 *
 *      Unless required by applicable law or agreed to in writing, software
 *      distributed under the License is distributed on an "AS IS" BASIS,
 *      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 *      See the License for the specific language governing permissions and
 *      limitations under the License.
 */

#include "AtlOptionalModDialog.h"
#include "ui_AtlOptionalModDialog.h"

#include <QInputDialog>
#include <QMessageBox>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QRegularExpression>

#include <algorithm>
#include <utility>

#include "Application.h"
#include "BuildConfig.h"
#include "Json.h"
#include "modplatform/atlauncher/ATLShareCode.h"
#include "settings/SettingsObject.h"

AtlOptionalModListModel::AtlOptionalModListModel(QObject* parent,
                                                 const ATLauncher::PackVersion& version,
                                                 QList<ATLauncher::VersionMod> mods)
    : QAbstractListModel(parent), m_version(version), m_mods(std::move(mods))
{
    for (int i = 0; i < m_mods.size(); i++) {
        const auto& mod = m_mods.at(i);
        m_index[mod.name] = i;
        for (const auto& dependency : mod.depends) {
            m_dependents[dependency].append(mod.name);
        }
    }

    for (int i = 0; i < m_mods.size(); i++) {
        if (m_mods.at(i).selected) {
            setMod(i, true);
        }
    }
}

AtlOptionalModListModel::~AtlOptionalModListModel()
{
    cancelShareCode();
}

QList<QString> AtlOptionalModListModel::getResult() const
{
    QList<QString> result;

    for (const auto& mod : m_mods) {
        if (m_selection[mod.name]) {
            result.push_back(mod.name);
        }
    }

    return result;
}

int AtlOptionalModListModel::rowCount(const QModelIndex& parent) const
{
    return parent.isValid() ? 0 : m_mods.size();
}

int AtlOptionalModListModel::columnCount(const QModelIndex& parent) const
{
    // Enabled, Name, Description
    return parent.isValid() ? 0 : 3;
}

QVariant AtlOptionalModListModel::data(const QModelIndex& index, int role) const
{
    if (!checkIndex(index, CheckIndexOption::IndexIsValid)) {
        return {};
    }
    const auto& mod = m_mods.at(index.row());

    if (role == Qt::DisplayRole) {
        if (index.column() == NameColumn) {
            return mod.name;
        }
        if (index.column() == DescriptionColumn) {
            return mod.description;
        }
    } else if (role == Qt::ToolTipRole) {
        if (index.column() == DescriptionColumn) {
            return mod.description;
        }
    } else if (role == Qt::ForegroundRole) {
        if (!mod.colour.isEmpty() && m_version.colours.contains(mod.colour)) {
            return QColor(QString("#%1").arg(m_version.colours[mod.colour]));
        }
    } else if (role == Qt::CheckStateRole) {
        if (index.column() == EnabledColumn) {
            return m_selection[mod.name] ? Qt::Checked : Qt::Unchecked;
        }
    }

    return {};
}

bool AtlOptionalModListModel::setData(const QModelIndex& index, [[maybe_unused]] const QVariant& value, int role)
{
    if (role != Qt::CheckStateRole || index.column() != EnabledColumn || !checkIndex(index, CheckIndexOption::IndexIsValid)) {
        return false;
    }

    const auto warning = warningAt(index.row());
    if (data(index, Qt::CheckStateRole).toInt() == Qt::Unchecked && !warning.isEmpty()) {
        const auto message = QString("%1<br><br>%2").arg(warning, tr("Are you sure that you want to enable this mod?"));
        if (QMessageBox::warning(qobject_cast<QWidget*>(parent()), tr("Warning"), message, QMessageBox::Yes | QMessageBox::No) !=
            QMessageBox::Yes) {
            return false;
        }
    }
    return toggleMod(index.row(), true);
}

QVariant AtlOptionalModListModel::headerData(int section, Qt::Orientation orientation, int role) const
{
    if (role == Qt::DisplayRole && orientation == Qt::Horizontal) {
        switch (section) {
            case EnabledColumn:
                return QString();
            case NameColumn:
                return QString("Name");
            case DescriptionColumn:
                return QString("Description");
        }
    }

    return {};
}

Qt::ItemFlags AtlOptionalModListModel::flags(const QModelIndex& index) const
{
    auto flags = QAbstractListModel::flags(index);
    if (index.isValid() && index.column() == EnabledColumn) {
        flags |= Qt::ItemIsUserCheckable;
    }
    return flags;
}

QString AtlOptionalModListModel::useShareCode(const QString& code)
{
    if (shareCodePending()) {
        return tr("An ATLauncher share code is already being checked.");
    }
    const auto trimmed = code.trimmed();
    static const QRegularExpression s_safeCode(R"(\A[^/\\%?#\s\p{Cc}]{1,256}\z)");
    if (trimmed == "." || trimmed == ".." || !s_safeCode.match(trimmed).hasMatch()) {
        return tr("Enter a valid ATLauncher share code.");
    }

    auto url = QUrl(BuildConfig.ATL_API_BASE_URL + "share-codes/");
#ifdef SHEEP_QA_PACK_FIXTURES
    if (trimmed == "sheep-qa" && qEnvironmentVariableIsSet("SHEEP_ATL_SHARE_MOCK_PORT")) {
        const auto port = qEnvironmentVariableIntValue("SHEEP_ATL_SHARE_MOCK_PORT");
        if (port < 1024 || port > 65535) {
            return tr("Invalid ATLauncher share fixture port.");
        }
        url = QUrl(QStringLiteral("http://127.0.0.1:%1/share-codes/").arg(port));
    }
#endif
    url.setPath(url.path() + trimmed, QUrl::DecodedMode);
    QNetworkRequest request(url);
    request.setHeader(QNetworkRequest::UserAgentHeader, APPLICATION->getUserAgent().toUtf8());
    request.setTransferTimeout(APPLICATION->settings()->get("RequestTimeout").toInt() * 1000);
    request.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::SameOriginRedirectPolicy);
    request.setAttribute(QNetworkRequest::CacheLoadControlAttribute, QNetworkRequest::AlwaysNetwork);
    request.setAttribute(QNetworkRequest::CacheSaveControlAttribute, false);

    // Net::Request logs the request URL and error response body.
    auto* reply = APPLICATION->network()->get(request);
    m_shareReply = reply;
    connect(reply, &QNetworkReply::finished, this, [this, reply] {
        m_shareReply.clear();
        reply->deleteLater();
        if (reply->error() != QNetworkReply::NoError) {
            const auto status = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
            emit shareCodeFinished(status == 404 ? tr("ATLauncher could not find that share code.")
                                                 : tr("Could not load the ATLauncher share code."));
            return;
        }
        emit shareCodeFinished(applyShareCode(reply->readAll()));
    });
    return {};
}

bool AtlOptionalModListModel::shareCodePending() const
{
    return !m_shareReply.isNull();
}

void AtlOptionalModListModel::cancelShareCode()
{
    auto* reply = m_shareReply.data();
    if (!reply) {
        return;
    }
    m_shareReply.clear();
    disconnect(reply, nullptr, this, nullptr);
    reply->abort();
    reply->deleteLater();
}

QString AtlOptionalModListModel::applyShareCode(const QByteArray& responseData)
{
    const auto doc = Json::requireDocument(responseData);
    ATLauncher::ShareCodeResponse response{};
    if (!doc || !ATLauncher::loadShareCodeResponse(response, doc->object())) {
        return tr("ATLauncher returned an invalid share code response.");
    }
    if (response.error) {
        return tr("ATLauncher could not apply that share code.");
    }

    m_selection.clear();
    for (const auto& mod : response.data.mods) {
        if (m_index.contains(mod.name)) {
            m_selection[mod.name] = mod.selected;
        }
    }

    selectionChanged();
    return {};
}

void AtlOptionalModListModel::selectRecommended()
{
    for (const auto& mod : m_mods) {
        m_selection[mod.name] = mod.recommended;
    }

    selectionChanged();
}

void AtlOptionalModListModel::clearAll()
{
    m_selection.clear();
    selectionChanged();
}

QString AtlOptionalModListModel::warningAt(int row) const
{
    if (row < 0 || row >= m_mods.size() || m_mods.at(row).warning.isEmpty()) {
        return {};
    }
    return m_version.warnings.value(m_mods.at(row).warning);
}

bool AtlOptionalModListModel::toggleMod(int row, bool confirmed)
{
    if (row < 0 || row >= m_mods.size()) {
        return false;
    }
    const auto enable = !m_selection.value(m_mods.at(row).name);
    if (enable && !confirmed && !warningAt(row).isEmpty()) {
        return false;
    }
    setMod(row, enable);
    selectionChanged();
    return true;
}

void AtlOptionalModListModel::selectionChanged()
{
    if (!m_mods.isEmpty()) {
        emit dataChanged(index(0, EnabledColumn), index(rowCount({}) - 1, EnabledColumn), { Qt::CheckStateRole });
    }
}

void AtlOptionalModListModel::setMod(int row, bool enable)
{
    const auto& mod = m_mods.at(row);

    if (m_selection[mod.name] == enable)
        return;

    m_selection[mod.name] = enable;

    // disable other mods in the group, if applicable
    if (enable && !mod.group.isEmpty()) {
        for (int i = 0; i < m_mods.size(); i++) {
            if (row != i && mod.group == m_mods.at(i).group) {
                setMod(i, false);
            }
        }
    }

    for (const auto& dependencyName : mod.depends) {
        const auto dependency = m_index.constFind(dependencyName);
        if (dependency == m_index.cend()) {
            continue;
        }
        if (enable) {
            if (m_selection.value(mod.name)) {
                setMod(*dependency, true);
            }
        } else if (m_mods.at(*dependency).effectively_hidden &&
                   std::ranges::none_of(m_dependents.value(dependencyName), [this](const auto& name) { return m_selection.value(name); })) {
            setMod(*dependency, false);
        }
    }

    // disable mods that depend on this one, if disabling
    if (!enable) {
        for (const auto& dependent : m_dependents.value(mod.name)) {
            setMod(m_index.value(dependent), false);
        }
    }
}

AtlOptionalModDialog::AtlOptionalModDialog(QWidget* parent, const ATLauncher::PackVersion& version, QList<ATLauncher::VersionMod> mods)
    : QDialog(parent), ui(new Ui::AtlOptionalModDialog)
{
    ui->setupUi(this);

    listModel = new AtlOptionalModListModel(this, version, mods);
    ui->treeView->setModel(listModel);

    ui->treeView->setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
    ui->treeView->header()->setSectionResizeMode(AtlOptionalModListModel::NameColumn, QHeaderView::ResizeToContents);
    ui->treeView->header()->setSectionResizeMode(AtlOptionalModListModel::DescriptionColumn, QHeaderView::Stretch);

    connect(ui->shareCodeButton, &QPushButton::clicked, this, &AtlOptionalModDialog::useShareCode);
    connect(ui->selectRecommendedButton, &QPushButton::clicked, listModel, &AtlOptionalModListModel::selectRecommended);
    connect(ui->clearAllButton, &QPushButton::clicked, listModel, &AtlOptionalModListModel::clearAll);
    connect(ui->installButton, &QPushButton::clicked, this, &QDialog::accept);
}

AtlOptionalModDialog::~AtlOptionalModDialog()
{
    delete ui;
}

void AtlOptionalModDialog::useShareCode()
{
    bool ok;
    auto shareCode = QInputDialog::getText(this, tr("Select a share code"), tr("Share code:"), QLineEdit::Normal, "", &ok);

    if (!ok) {
        // If the user cancels the dialog, we don't need to show any error dialogs.
        return;
    }

    if (shareCode.isEmpty()) {
        QMessageBox box;
        box.setIcon(QMessageBox::Warning);
        box.setText(tr("No share code specified!"));
        box.exec();
        return;
    }

    listModel->useShareCode(shareCode);
}
